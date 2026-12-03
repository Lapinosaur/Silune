"""Exercise native multi-selection, group naming and one-step undo."""
from contextlib import contextmanager
import ctypes
import json
from pathlib import Path
import sqlite3
import sys
import tempfile

from threading import Thread
from http.server import ThreadingHTTPServer
from verify_parked_tab_archive import debug_app
from verify_swipe import Fixture
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu


@contextmanager
def control_held(hwnd, *, shift=False):
    thread = user.GetWindowThreadProcessId(hwnd, None)
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    assert user.AttachThreadInput(caller, thread, True)
    original = (ctypes.c_ubyte * 256)()
    assert user.GetKeyboardState(original)
    try:
        keys = (ctypes.c_ubyte * 256).from_buffer_copy(original)
        keys[0x11] = keys[0xa2] = 0x80
        if shift:
            keys[0x10] = keys[0xa0] = 0x80
        assert user.SetKeyboardState(keys)
        yield
    finally:
        user.SetKeyboardState(original)
        user.AttachThreadInput(caller, thread, False)


def drag_selection(hwnd, source, target, *, cancel=False):
    user.SendMessageW(hwnd, 0x201, 1, source)
    user.SendMessageW(hwnd, 0x200, 1, target)
    if cancel:
        user.SendMessageW(hwnd, 0x100, 0x1b, 1)
    user.SendMessageW(hwnd, 0x202, 0, target)


def exercise(exe, undo, origin, existing=False, drag=False, cancel=False):
    urls = [origin + suffix for suffix in ("/a", "/b", "/c")]
    if existing:
        urls.append(origin + "/d")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        profile = Path(root) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('pins.list',0);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
            """)
            state = {"active":0, "tabs":[{"url":url} for url in urls]}
            if existing:
                state["tabs"][-1]["group"] = "Reading"
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
            db.commit()
            with debug_app(exe, root) as (proc, hwnd, ctx):
                def active_page():
                    ctx.cookies()
                    return next((p for p in ctx.pages if p.url == urls[0]),None)
                page = wait(active_page, "active page")
                wait(lambda: user.GetDlgItem(hwnd, 380), "browser controls")
                scale = user.GetDpiForWindow(hwnd) / 96
                third = round(70*scale) | (round(126*scale)<<16)
                user.SendMessageW(hwnd,0x201,9,third)
                user.SendMessageW(hwnd,0x202,8,third)
                if drag:
                    target = round(70*scale) | (round(156*scale)<<16)
                    drag_selection(hwnd, third, target, cancel=cancel)
                else:
                    user.PostMessageW(hwnd,0x205,0,third)
                    if existing:
                        menu(proc.pid, hwnd, "Move to Reading")
                    else:
                        menu(proc.pid,hwnd,"New group from 2 tabs")
                        edit = wait(lambda: next(iter(windows(proc.pid,"Edit",hwnd)),None),"group name")
                        user.SendMessageW(edit,0x0c,0,"Reading")
                        user.PostMessageW(edit,0x100,13,1)
                        wait(lambda: not user.IsWindowVisible(edit),"group name applied")
                if undo:
                    armed = "window[Symbol.for('aeris.lastTabUndo')]"
                    page.wait_for_function(f"{armed} && !{armed}.signal.aborted", timeout=8000)
                    page.keyboard.press("Control+z")
                    page.wait_for_function(f"{armed}.signal.aborted")
            saved = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
            assert [t["url"] for t in saved["tabs"]] == urls, saved
            expected = [None]*3 if undo or cancel else ["Reading",None,"Reading"]
            assert [t.get("group") for t in saved["tabs"]] == expected + (["Reading"] if existing else []), saved


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            for existing, undo in ((False, False), (False, True), (True, False), (True, True)):
                exercise(str(Path(sys.argv[1]).resolve()), undo, f"http://127.0.0.1:{server.server_port}", existing)
                print("Verified", "one-step group undo" if undo else "grouping nonadjacent tabs", "existing group" if existing else "new group", flush=True)
            for undo, cancel in ((False, False), (True, False), (False, True)):
                exercise(str(Path(sys.argv[1]).resolve()), undo, f"http://127.0.0.1:{server.server_port}", existing=True, drag=True, cancel=cancel)
                print("Verified group drag", "undo" if undo else "cancel" if cancel else "drop", flush=True)
        finally:
            server.shutdown()
