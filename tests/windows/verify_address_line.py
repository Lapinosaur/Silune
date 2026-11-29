"""Exercise the persistent address line and floating tab suggestions on an isolated Windows desktop."""
import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread

from verify_link_preview import user, wait, windows


def bounds(hwnd):
    rect = wintypes.RECT()
    assert user.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect


def value(hwnd):
    buf = ctypes.create_unicode_buffer(2048)
    user.SendMessageW(hwnd, 0x0D, len(buf), ctypes.byref(buf))
    return buf.value


def shortcut(hwnd, key, ready):
    other = user.GetWindowThreadProcessId(hwnd, None)
    own = ctypes.windll.kernel32.GetCurrentThreadId()
    assert user.AttachThreadInput(own, other, True)
    original = (ctypes.c_ubyte * 256)()
    assert user.GetKeyboardState(original)
    try:
        keys = (ctypes.c_ubyte * 256).from_buffer_copy(original)
        keys[0x11] = keys[0xA2] = 0x80
        assert user.SetKeyboardState(keys)
        user.PostMessageW(hwnd, 0x100, ord(key), 1)
        return wait(ready, "Ctrl+" + key)
    finally:
        user.SetKeyboardState(original)
        user.AttachThreadInput(own, other, False)


def put(edit, words):
    user.SendMessageW(edit, 0xB1, 0, -1)
    for character in words:
        user.PostMessageW(edit, 0x102, ord(character), 1)
    wait(lambda: value(edit) == words, "address input " + words)


def rows(listbox):
    labels = []
    for index in range(user.SendMessageW(listbox, 0x18B, 0, 0)):
        length = user.SendMessageW(listbox, 0x18A, index, 0)
        buf = ctypes.create_unicode_buffer(length + 1)
        user.SendMessageW(listbox, 0x189, index, ctypes.byref(buf))
        labels.append(buf.value)
    return labels


def run(exe, base, *, home=False):
    with TemporaryDirectory(prefix="Aeris-Address-", ignore_cleanup_errors=True) as tmp:
        data = Path(tmp) / "AerisPrototype"
        data.mkdir()
        db = sqlite3.connect(data / "library.sqlite")
        tabs = [{"url": base + "/front"}] + [
            {"url": base + "/" + prefix + str(n), "named": True, "title": "Coastal field " + prefix + str(n), "pinned": prefix == "pin"}
            for prefix, count in [("tab", 4), ("pin", 3)] for n in range(count)
        ]
        db.executescript("""
            CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            INSERT INTO visual_preferences VALUES('address.shown',1),('address.place',1);
            CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            INSERT INTO workspace_settings VALUES('newtab.floating',1),('newtab.arc',1);
            CREATE TABLE entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url));
        """)
        db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"tabs": [{"url":"aeris://start"}] if home else tabs, "active":0})])
        db.execute("INSERT INTO entries VALUES('aeris://bookmarks',?,'Coastal field bookmarked place')", [base + "/bookmark"])
        db.execute("INSERT INTO entries VALUES('aeris://bookmarks',?,'Field coastal atlas')", [base + "/atlas"])
        db.commit()
        db.close()
        app = subprocess.Popen([exe], env=dict(os.environ, LOCALAPPDATA=tmp))
        try:
            hwnd = wait(lambda: next(iter(windows(app.pid, "AerisPrototypeWindow")), None), "browser")
            def first(cls):
                return next(iter(windows(app.pid, cls, hwnd)), None)
            def inline():
                h = first("Edit")
                return h if h and bounds(h).top - bounds(hwnd).top < 140 else None
            def hidden():
                return not first("Edit")
            if home:
                initial = wait(lambda: first("Edit"), "centered new-tab field")
                assert bounds(initial).top - bounds(hwnd).top > 140
            else:
                wait(lambda: first("AerisPageHost"), "page host")
            edit = shortcut(hwnd, "L", inline)
            if not home:
                wait(lambda: value(edit) == base + "/front", "restored active page")
            put(edit, "coastal field")
            lst = wait(lambda: first("ListBox"), "inline local bookmark suggestions")
            assert rows(lst) == [base + "/bookmark", base + "/atlas"], rows(lst)
            assert user.SendMessageW(lst, 0x188, 0, 0) == -1
            scale = user.GetDpiForWindow(hwnd) / 96
            def aligned():
                er, lr = bounds(edit), bounds(lst)
                return abs(er.left - lr.left - 8 * scale) < 2 and abs(lr.right - er.right - 8 * scale) < 2 and 2*scale <= lr.top-er.bottom <= 8*scale
            assert aligned(), (bounds(edit).left, bounds(lst).left)
            if home:
                user.PostMessageW(edit, 0x100, 0x1B, 1)
                wait(hidden, "dismissed home address line")
                return {"home_keeps_centered_entry_and_ctrl_l_edits_the_persistent_line": True}
            assert first("AerisPageHost")
            wr = bounds(hwnd)
            assert user.SetWindowPos(hwnd, None, wr.left, wr.top, wr.right-wr.left-96, wr.bottom-wr.top, 0x14)
            wait(aligned, "popup remains aligned after window resize")
            user.PostMessageW(edit, 0x100, 0x28, 1)
            wait(lambda: user.SendMessageW(lst, 0x188, 0, 0) == 0, "Down selects bookmark")
            user.PostMessageW(edit, 0x100, 13, 1)
            wait(hidden, "bookmark navigation")
            edit = shortcut(hwnd, "L", inline)
            wait(lambda: value(edit) == base + "/bookmark", "bookmark destination")
            user.PostMessageW(edit, 0x100, 0x1B, 1)
            wait(hidden, "closed address line")

            def floating():
                h = first("Edit")
                return h if h and bounds(h).top-bounds(hwnd).top > 140 else None
            edit = shortcut(hwnd, "T", floating)
            put(edit, "field coas")
            lst = wait(lambda: first("ListBox") if first("ListBox") and len(rows(first("ListBox"))) == 7 else None, "ranked tab results")
            labels = rows(lst)
            assert all("Open tab" in label for label in labels[:3]) and all("Pinned tab" in label for label in labels[3:5]), labels
            assert labels[5] == base + "/atlas", labels
            assert user.SendMessageW(lst, 0x188, 0, 0) == 0 and first("AerisPageHost")
            chosen = labels[3].split(" \u2014 ")[0].split()[-1]
            for _ in range(3):
                user.PostMessageW(edit, 0x100, 0x28, 1)
            wait(lambda: user.SendMessageW(lst, 0x188, 0, 0) == 3, "selected pin")
            user.PostMessageW(edit, 0x100, 13, 1)
            wait(hidden, "selected existing pinned tab")
            edit = shortcut(hwnd, "L", inline)
            wait(lambda: value(edit) == base + "/" + chosen, "correct pin is active")
            user.PostMessageW(edit, 0x100, 0x1B, 1)
            wait(hidden, "closed address line")
            edit = shortcut(hwnd, "T", floating)
            put(edit, base + "/unmatched")
            user.PostMessageW(edit, 0x100, 13, 1)
            wait(hidden, "unmatched address navigated")
            edit = shortcut(hwnd, "L", inline)
            wait(lambda: value(edit) == base + "/unmatched", "unmatched floating address")
            user.PostMessageW(hwnd, 0x10, 0, 0)
            assert app.wait(timeout=10) == 0
            with sqlite3.connect(data / "library.sqlite") as saved:
                deck = json.loads(saved.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                urls = [tab["url"] for tab in deck["tabs"]]
                assert len(urls) == len(tabs) + 1 and urls.count(base + "/" + chosen) == 1, urls
                assert urls[deck["active"]] == base + "/unmatched" and base + "/bookmark" in urls
            return {
                "unselected_local_bookmark_opened_with_down_and_return": True,
                "inline_list_tracks_full_address_line_after_resize": True,
                "floating_matches_three_open_tabs_and_two_pins_across_tokens": True,
                "other_matching_places_stay_below_open_tabs": True,
                "floating_field_selects_existing_pin_and_keeps_page_visible": True,
                "unmatched_floating_address_opens_in_a_new_tab": True,
            }
        finally:
            if app.poll() is None:
                for hwnd in windows(app.pid, "AerisPrototypeWindow"):
                    user.PostMessageW(hwnd, 0x10, 0, 0)
                try:
                    app.wait(timeout=6)
                except subprocess.TimeoutExpired:
                    app.terminate()
                    app.wait()


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"<title>Local page</title><body>Local page")
        def log_message(self, *_):
            pass
    server = ThreadingHTTPServer(("127.0.0.1", 0), Page)
    Thread(target=server.serve_forever, daemon=True).start()
    try:
        base = f"http://127.0.0.1:{server.server_port}"
        exe = str(Path(sys.argv[1]).resolve())
        print(json.dumps({**run(exe, base), **run(exe, base, home=True)}, indent=2))
    finally:
        server.shutdown()
