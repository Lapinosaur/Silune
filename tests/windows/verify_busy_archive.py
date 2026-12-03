"""Keep an inspected page or pending script dialog alive across an actual retirement sweep."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sys
import tempfile
import threading
import time

import win32gui

from native_context_menu import invoke_context_item
from verify_browser_controls import application, chord
from verify_file_download_archive import seed
from verify_parked_tab_archive import debug_app, page_with_title, wait
from verify_split_archive import Page
from verify_twin_archive import ARGS


def inspector_window(url, exclude=None):
    found = []
    def visit(hwnd, _):
        if (hwnd != exclude and win32gui.GetClassName(hwnd) == "Chrome_WidgetWin_1"
                and win32gui.GetWindowText(hwnd) == "DevTools - " + url.split("://")[1]):
            found.append(hwnd)
    win32gui.EnumWindows(visit, None)
    return next(iter(found), None)


def open_toolbar_inspector(hwnd):
    bar = win32gui.FindWindowEx(hwnd, None, "AerisLocalDeveloperBar", None)
    assert bar and win32gui.IsWindowVisible(bar)
    win32gui.PostMessage(bar, 0x111, 1, 0)


def verify(exe, base, mode):
    now = int(time.time())
    owner = base + "/Owner"
    duplicate = mode in ("duplicate", "context", "two-inspectors")
    marker = owner if duplicate else base + "/Other"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        clock = root / "split-clock"
        clock.write_text(str(now))
        with seed(root, [{"url": url, "touched": now} for url in (marker, owner)]) as db:
            db.execute("INSERT INTO desktop_settings VALUES('developer_local',1)")
            db.commit()
            with debug_app(exe, tmp, *ARGS, no_defaults=True) as (_, hwnd, ctx):
                marker_page = wait(lambda: page_with_title(ctx, "Owner" if duplicate else "Other"), "first page loaded")
                if duplicate:
                    marker_page.evaluate("document.title = 'Other copy'")
                first_tool = None
                if mode == "two-inspectors":
                    # Start with the toolbar on one copy, then inspect the other copy from its menu.
                    open_toolbar_inspector(hwnd)
                    first_tool = wait(lambda: inspector_window(owner), "first inspector appeared")
                page = chord(hwnd, ord("2"), lambda: page_with_title(ctx, "Owner"))
                dialogs = []
                if mode in ("context", "two-inspectors"):
                    page.locator("textarea").click(button="right")
                    # Exercise a menu held longer than the post-selection window-binding timeout.
                    if mode == "context":
                        time.sleep(5)
                    wait(lambda: invoke_context_item("Inspect"), "native Inspect menu item")
                    tool = wait(lambda: inspector_window(owner, first_tool), "native inspector opened from menu")
                elif mode != "dialog":
                    open_toolbar_inspector(hwnd)
                    tool = wait(lambda: inspector_window(owner), "native inspector opened")
                else:
                    page.on("dialog", lambda dialog: dialogs.append(dialog))
                history = chord(hwnd, ord("Y"), lambda: page_with_title(ctx, "History"))
                history.get_by_role("button", name="Archived tabs", exact=True).click()
                if mode == "dialog":
                    page.evaluate("setTimeout(() => document.body.dataset.answer = prompt('Keep this question open', 'Draft answer'), 0)")
                    def pending():
                        history.wait_for_timeout(30)
                        return next(iter(dialogs), None)
                    dialog = wait(pending, "prompt shown in background tab")
                    assert dialog.type == "prompt" and dialog.default_value == "Draft answer"
                pending_clock = clock.with_suffix(".tmp")
                pending_clock.write_text(str(now + 13 * 3600))
                pending_clock.replace(clock)

                def entries():
                    return set(db.execute("SELECT store,url FROM archived_tabs"))
                if first_tool:
                    history.wait_for_timeout(2200)
                    assert not entries() and not page.is_closed() and not marker_page.is_closed()
                    win32gui.PostMessage(first_tool, 0x10, 0, 0)
                    wait(lambda: not win32gui.IsWindow(first_tool), "first inspector closed")
                wait(lambda: (1, marker) in entries(), "unrelated loaded tab retired during activity")
                if duplicate:
                    wait(lambda: (ctx.cookies(), marker_page.is_closed())[1], "uninspected copy retired")
                history.wait_for_timeout(2200)
                assert entries() == {(1, marker)} and not page.is_closed()
                if mode != "dialog":
                    assert win32gui.IsWindow(tool)
                    win32gui.PostMessage(tool, 0x10, 0, 0)
                    wait(lambda: not win32gui.IsWindow(tool), "native inspector closed")
                else:
                    dialog.accept("Confirmed")
                    assert page.locator("body").get_attribute("data-answer") == "Confirmed"
                wait(lambda: entries() == {(1, marker), (1, owner)}, "owner retired after activity ended")
                wait(lambda: (ctx.cookies(), page.is_closed())[1], "protected page retired after activity ended")
                row = history.locator("#history-archive-view .archive-row").filter(has_text=owner)
                row.get_by_role("button", name="Reopen").click()
                reopened = wait(lambda: page_with_title(ctx, "Owner"), "page reopened in owning profile")
                assert reopened.url == owner and entries() == (set() if duplicate else {(1, marker)})
    print("Passed archive protection and recovery:", mode, flush=True)


def verify_native_prompt(exe):
    """Confirm that listening for page activity preserves the built-in prompt and its reply."""
    import comtypes.client as com
    com.GetModule("UIAutomationCore.dll")
    from comtypes.gen import UIAutomationClient as ui

    answered = threading.Event()

    class Prompt(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            if self.path == "/":
                self.wfile.write(b"<title>Question</title><script>setTimeout(() => "
                                 b"fetch('/answer/' + prompt('Question', 'Accepted')), 100)</script>")
            elif self.path == "/answer/Accepted":
                answered.set()

        def log_message(self, *_):
            pass

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Prompt) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with seed(Path(tmp), [{"url": f"http://127.0.0.1:{server.server_port}/"}]), application(exe, tmp) as (_, hwnd):
                automation = com.CreateObject(ui.CUIAutomation, interface=ui.IUIAutomation)
                name = automation.CreatePropertyCondition(ui.UIA_NamePropertyId, "OK")
                button = automation.CreatePropertyCondition(ui.UIA_ControlTypePropertyId, ui.UIA_ButtonControlTypeId)
                condition = automation.CreateAndCondition(button, name)
                root = automation.ElementFromHandle(hwnd)
                submit = wait(lambda: root.FindFirst(ui.TreeScope_Descendants, condition), "native OK button")
                submit.GetCurrentPattern(ui.UIA_InvokePatternId).QueryInterface(ui.IUIAutomationInvokePattern).Invoke()
                assert answered.wait(8), "the web page did not receive the native prompt response"
        finally:
            server.shutdown()
    print("Passed built-in prompt and response with no remote debugger", flush=True)


if __name__ == "__main__":
    if sys.argv[2:] == ["native"]:
        verify_native_prompt(str(Path(sys.argv[1]).resolve()))
        sys.exit(0)
    with ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for mode in sys.argv[2:] or ("inspector", "dialog", "duplicate", "context", "two-inspectors"):
                verify(str(Path(sys.argv[1]).resolve()), f"http://127.0.0.1:{server.server_port}", mode)
        finally:
            server.shutdown()
