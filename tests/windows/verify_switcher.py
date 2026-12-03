"""Exercise the native tab switcher using a temporary profile and loopback pages."""

import ctypes
import json
import sqlite3
import sys
import tempfile
import threading
import time
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu


def gesture(hwnd, *keys):
    """Hold Ctrl in this fixture window's input queue, including repeat flags."""
    owner = ctypes.c_ulong()
    thread = user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    assert user.AttachThreadInput(caller, thread, True)
    previous = (ctypes.c_ubyte * 256)()
    assert user.GetKeyboardState(previous)
    try:
        wait(lambda: windows(owner.value, "AerisPageHost", hwnd), "ready page host")
        wait(lambda: not windows(owner.value, "#32768"), "native menus dismissed")
        user.SetActiveWindow(hwnd)
        user.SetFocus(hwnd)
        assert user.GetFocus() == hwnd
        held = (ctypes.c_ubyte * 256).from_buffer_copy(previous)
        for modifier in (0x10, 0x12, 0xA0, 0xA1, 0xA4, 0xA5):
            held[modifier] = 0
        held[0x11] = held[0xA2] = 0x80
        # WebView2 may still be moving focus after its first document reports
        # load. Let that transition complete before posting a keyboard chord.
        time.sleep(0.4)
        user.SetFocus(hwnd)
        assert user.SetKeyboardState(held)
        assert user.PostMessageW(hwnd, 0x100, 9, 1)
        wait(
            lambda: not windows(owner.value, "AerisPageHost", hwnd), "switcher revealed"
        )
        for key, repeated in keys:
            assert user.PostMessageW(hwnd, 0x100, key, 1 | (int(repeated) << 30))
        assert user.PostMessageW(hwnd, 0x101, 0x11, 0xC0000001)
        wait(lambda: windows(owner.value, "AerisPageHost", hwnd), "page host restored")
    finally:
        user.SetKeyboardState(previous)
        user.AttachThreadInput(caller, thread, False)


def verify(exe):
    requests = Counter()
    visible = {}
    checks = {}

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests[self.path] += 1
            body = b"""<title>Switcher fixture</title><script>
            function report(){fetch('/visible',{method:'POST',body:location.pathname+' '+document.visibilityState})}
            document.addEventListener('visibilitychange',report);
            window.addEventListener('load',report);
            </script>"""
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_POST(self):
            path, state = (
                self.rfile.read(int(self.headers["Content-Length"])).decode().split()
            )
            visible[path] = state
            self.send_response(204)
            self.end_headers()

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            folder = Path(tmp) / "AerisPrototype"
            folder.mkdir()
            url = f"http://127.0.0.1:{server.server_port}"
            tabs = [
                dict(url=url + path) for path in ["/one", "/two", "/three", "/four"]
            ]
            start = json.dumps(dict(active=0, tabs=tabs))
            with sqlite3.connect(folder / "library.sqlite") as db:
                db.execute(
                    "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
                )
                db.execute("INSERT INTO session VALUES(1,?)", [start])
                db.commit()
                with application(exe, tmp) as (proc, hwnd):
                    wait(lambda: visible.get("/one") == "visible", "first document")
                    gesture(hwnd, (ord("M"), False), (27, False))
                    assert not requests["/two"] and visible["/one"] == "visible", (
                        requests,
                        visible,
                    )
                    checks[
                        "muting_a_deferred_card_preserves_focus_and_defers_loading"
                    ] = True
                    gesture(hwnd, (ord("R"), False), (27, False))
                    wait(lambda: visible.get("/two") == "hidden", "background reload")
                    assert requests["/two"] == 1 and visible["/one"] == "visible"
                    checks["reload_wakes_only_the_selected_card_in_background"] = True
                    gesture(hwnd)
                    wait(lambda: visible.get("/two") == "visible", "selected tab")
                    scale = user.GetDpiForWindow(hwnd) / 96
                    point = round(98 * scale) << 16 | round(72 * scale)
                    user.PostMessageW(hwnd, 0x205, 0, point)
                    menu(proc.pid, hwnd, "Site information")
                    menu(proc.pid, hwnd, "Unmute tab")
                    checks["deferred_mute_reaches_the_native_webview_on_creation"] = (
                        True
                    )
                    gesture(hwnd, (ord("W"), False), (ord("W"), True), (27, False))
                    assert not requests["/three"] and not requests["/four"]
                saved = json.loads(
                    db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
                )
                assert [t["url"] for t in saved["tabs"]] == [t["url"] for t in tabs[1:]]
                assert saved["active"] == 0
                checks["holding_close_removes_one_card_and_preserves_other_tabs"] = True
                db.execute(
                    "INSERT OR REPLACE INTO workspace_settings VALUES('switcher.keys',0)"
                )
                db.execute("UPDATE session SET state=? WHERE id=1", [start])
                db.commit()
                visible.clear()
                before = requests.copy()
                with application(exe, tmp) as (_, hwnd):
                    wait(lambda: visible.get("/one") == "visible", "restarted document")
                    gesture(hwnd, (ord("W"), False))
                saved = json.loads(
                    db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
                )
                assert [t["url"] for t in saved["tabs"]] == [t["url"] for t in tabs]
                assert saved["active"] == 0 and requests["/two"] == before["/two"]
                checks["disabled_card_actions_cancel_and_leave_the_row_intact"] = True
    finally:
        server.shutdown()
        server.server_close()
    return checks


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
