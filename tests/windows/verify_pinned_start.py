"""Verify a pins-only launch using real requests and a disposable Windows profile."""
import json
import sqlite3
import sys
import tempfile
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread

from verify_browser_controls import application
from verify_link_preview import user, wait, windows


def verify(exe):
    seen = set()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            seen.add(self.path)
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"<title>Fixture</title>")

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        Thread(target=server.serve_forever, daemon=True).start()
        origin = f"http://127.0.0.1:{server.server_port}"
        pins = [{"url": origin + path, "pinned": True} for path in ("/one", "/two")]
        store = Path(root) / "AerisPrototype"
        store.mkdir()
        database = store / "library.sqlite"
        with sqlite3.connect(database) as db:
            db.executescript("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"tabs": pins, "active": 1})])

        for action in ("cancel", "pin", "submit"):
            seen.clear()
            with application(exe, root) as (process, hwnd):
                edit = wait(lambda: next((h for h in windows(process.pid, "Edit", hwnd) if user.IsWindowVisible(h)), None), "temporary new tab")
                time.sleep(0.5)
                assert not seen, seen
                if action == "cancel":
                    user.SendMessageW(edit, 0x0C, 0, "unfinished")
                    point = (200 << 16) | 480
                    for msg in (0x201, 0x202):
                        user.SendMessageW(hwnd, msg, int(msg == 0x201), point)
                    time.sleep(0.2)
                    assert user.IsWindowVisible(edit) and user.SendMessageW(edit, 0x0E, 0, 0) == 10
                    import win32gui
                    scale = user.GetDpiForWindow(hwnd) / 96
                    height = win32gui.GetClientRect(hwnd)[3]
                    point = ((height - round(22 * scale)) << 16) | round(22 * scale)
                    for visible in (False, True):
                        for msg in (0x201, 0x202):
                            user.PostMessageW(hwnd, msg, int(msg == 0x201), point)
                        wait(lambda: bool(user.IsWindowVisible(edit)) == visible, "settings round trip")
                    assert user.SendMessageW(edit, 0x0E, 0, 0) == 10
                    user.SendMessageW(edit, 0x100, 0x1B, 0)
                    wait(lambda: not user.IsWindowVisible(edit), "dismissed draft")
                    time.sleep(0.5)
                    assert not seen, seen
                elif action == "pin":
                    scale = user.GetDpiForWindow(hwnd) / 96
                    point = (round(68 * scale) << 16) | round(23 * scale)
                    for msg in (0x201, 0x202):
                        user.SendMessageW(hwnd, msg, int(msg == 0x201), point)
                    wait(lambda: "/one" in seen, "selected pin loaded")
                    assert "/two" not in seen
                else:
                    user.SendMessageW(edit, 0x0C, 0, origin + "/article")
                    user.SendMessageW(edit, 0x100, 0x0D, 0)
                    wait(lambda: "/article" in seen, "submitted page loaded")
                    assert not seen.intersection(("/one", "/two")), seen
            with sqlite3.connect(database) as db:
                tabs = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])["tabs"]
            assert [t["url"] for t in tabs] == [p["url"] for p in pins] + ([origin + "/article"] if action == "submit" else [])
        server.shutdown()


if __name__ == "__main__":
    verify(str(Path(sys.argv[1]).resolve()))
    print("Verified pins-only startup, cancellation, explicit pin selection, submission and session persistence.")
