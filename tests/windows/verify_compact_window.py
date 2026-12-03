"""Keep a compact window's live WebView, saved Space, and prior tab session."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import threading
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

from playwright.sync_api import sync_playwright

from verify_browser_controls import application, chord
from verify_link_preview import user, windows
from verify_windows_setup import endpoint, wait


def bounds(hwnd):
    rect = wintypes.RECT()
    assert user.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect.right - rect.left, rect.bottom - rect.top


def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    requests = Counter()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests[self.path] += 1
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(b"<!doctype html><title>Compact fixture</title><input id='draft'><div style='height:3000px'></div>")

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    try:
        for method in ["dismiss", "button", "shortcut", "full"]:
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root, socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
                sock.close()
                data = Path(root) / "AerisPrototype"
                data.mkdir()
                database = data / "library.sqlite"
                state = {"active": 0, "space": 1, "tabs": [{"url": base + "/previous", "title": "Saved tab", "group": "Reading"}]}
                if method == "full":
                    state["tabs"] = [{"url": f"{base}/previous/{index}"} for index in range(32)]
                with sqlite3.connect(database) as db:
                    db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
                    db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
                    db.execute("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                    db.execute("INSERT INTO desktop_settings VALUES('external_compact',1)")
                    db.execute("INSERT INTO desktop_settings VALUES('updates.automatic',0)")
                    if method == "dismiss":
                        db.execute("""CREATE TABLE recently_closed_windows(id INTEGER PRIMARY KEY,slot INTEGER NOT NULL,
                                   profile INTEGER NOT NULL,space INTEGER NOT NULL,closed INTEGER NOT NULL,
                                   state TEXT NOT NULL,claimed INTEGER NOT NULL DEFAULT 0)""")
                        db.execute("INSERT INTO recently_closed_windows VALUES(7, 2, 1, 1, 1, ?, 0)", [json.dumps(state)])
                db.close()
                arguments = (f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 "
                             "--proxy-server=http://127.0.0.1:9 --disable-background-networking")
                with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=arguments):
                    with application(exe, root, "--open", f"{base}/{method}") as (process, hwnd), sync_playwright() as driver:
                        browser = driver.chromium.connect_over_cdp(wait(lambda: endpoint(port), "fixture WebView"))
                        context = browser.contexts[0]
                        def live_page():
                            if context.pages:
                                context.pages[0].wait_for_timeout(40)
                            return next((page for page in context.pages if page.url == f"{base}/{method}"), None)
                        live = wait(live_page, "external page")
                        def keep_button():
                            return next((button for button in windows(process.pid, "Button", hwnd)
                                         if user.GetDlgCtrlID(button) == 0x764), None)
                        button = wait(keep_button, "accessible Open in Silune button")
                        title = ctypes.create_unicode_buffer(100)
                        user.SendMessageW(button, 0x000d, len(title), ctypes.byref(title))  # WM_GETTEXT
                        assert title.value == "Open in Silune"
                        assert requests["/previous"] == 0
                        if method == "full":
                            user.PostMessageW(button, 0x00f5, 0, 0)
                            def capacity_notice():
                                for dialog in windows(process.pid, "#32770"):
                                    caption = ctypes.create_unicode_buffer(100)
                                    user.GetWindowTextW(dialog, caption, len(caption))
                                    if caption.value == "Open in Silune":
                                        return dialog
                            dialog = wait(capacity_notice, "full Space notice")
                            confirm = wait(lambda: next(iter(windows(process.pid, "Button", dialog)), None), "notice confirmation")
                            user.PostMessageW(confirm, 0x00f5, 0, 0)
                            wait(lambda: not user.IsWindowVisible(dialog), "notice dismissed")
                            assert keep_button() and live.url == base + "/full"
                        elif method != "dismiss":
                            narrow = bounds(hwnd)
                            live.locator("#draft").fill("unsent draft")
                            live.evaluate("""() => {
                                window.compactToken = crypto.randomUUID();
                                history.pushState({step: 1}, '', '#details');
                                scrollTo({top: 360, behavior: 'instant'});
                            }""")
                            token = live.evaluate("window.compactToken")
                            expanded = lambda: not keep_button() and bounds(hwnd)[0] > narrow[0]
                            if method == "button":
                                user.SendMessageW(button, 0x00f5, 0, 0)  # BM_CLICK
                                wait(expanded, "button expands the original HWND")
                            else:
                                chord(hwnd, ord("O"), expanded)
                            assert live.evaluate("window.compactToken") == token
                            assert live.locator("#draft").input_value() == "unsent draft"
                            assert live.evaluate("history.state.step === 1 && window.scrollY > 100")
                            assert requests[f"/{method}"] == 1 and requests["/previous"] == 0
                with sqlite3.connect(database) as db:
                    saved = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                    if method == "dismiss":
                        assert db.execute("SELECT count(*) FROM recently_closed_windows WHERE id=7").fetchone()[0] == 1
                db.close()
                if method in {"dismiss", "full"}:
                    assert saved == state
                else:
                    assert saved["tabs"][0]["group"] == "Reading"
                    assert [t["url"].split("#")[0] for t in saved["tabs"]] == [base + "/previous", base + "/" + method]
                    assert saved["active"] == 1
        print("PASS: dismissal and archive, native button, Ctrl+O, existing HWND and WebView, form, scroll, history, dormant session, persistence and full Space")
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
