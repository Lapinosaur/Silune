"""Send native gestures to a disposable Silune window and verify its saved tab order."""

import ctypes
from ctypes import wintypes
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import time

from verify_browser_controls import application
from verify_link_preview import user, wait, windows


def run(exe, horizontal, gesture, reduced=False):
    pins = gesture in ("pins", "boundary")
    overflow = gesture.startswith("overflow")
    urls = ([f"http://127.0.0.1:1/tab/{i}" for i in range(32)] if overflow else
            ["aeris://scroll", "aeris://history", "aeris://bookmarks"])
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        folder = Path(root) / "AerisPrototype"
        folder.mkdir()
        with sqlite3.connect(folder / "library.sqlite", timeout=5) as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('toolbar.left',0);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
            """)
            if overflow:
                # Edge autoscroll belongs to the explicitly single-row strip.
                if horizontal:
                    db.execute("INSERT INTO visual_preferences VALUES('tabs.wrapRows',0)")
                db.executemany("INSERT INTO visual_preferences VALUES(?,0)",
                               [(f"show.{key}",) for key in ("back", "forward", "reload", "extensions", "bookmarks")])
                db.executescript("""
                    CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO workspace_settings VALUES('spaces.buttons',0);
                """)
            if reduced:
                db.execute("INSERT INTO visual_preferences VALUES('motion.instant',1)")
            state = {"horizontal": horizontal, "active": 0,
                     "tabs": [{"url": url, "title": f"Test tab {i} with a long name to reach the maximum tab width", "named": True}
                              for i, url in enumerate(urls)]}
            if pins:
                for tab in state["tabs"][:2]:
                    tab["pinned"] = True
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
            db.commit()
            with application(exe, root) as (proc, hwnd):
                scale = user.GetDpiForWindow(hwnd) / 96
                width, height = (760, 485) if overflow else (1200, 800)
                user.SetWindowPos(hwnd, 0, 0, 0, round(width*scale), round(height*scale), 0x16)
                wait(lambda: windows(proc.pid, "Edit", hwnd) or user.FindWindowExW(hwnd, 0, "Edit", None),
                     "native address field created")
                time.sleep(.8)
                def mouse(message, coord):
                    x, y = (coord, 24) if horizontal else (70, coord)
                    if pins and not horizontal:
                        x, y = coord, 68
                        if gesture == "boundary" and message != 0x201:
                            x, y = 70, 120
                    p = (round(y*scale) << 16) | round(x*scale)
                    user.SendMessageW(hwnd, message, int(message != 0x202), p)
                start, before, after = (106, 388, 400) if horizontal else (67, 94, 103)
                if pins:
                    start, after = (90, 127) if horizontal else (25, 69)
                    if horizontal and gesture == "boundary":
                        after = 220
                if gesture == "reverse":
                    start, after = after, start - 4
                if overflow:
                    client = wintypes.RECT()
                    assert user.GetClientRect(hwnd, ctypes.byref(client))
                    # Only the window and New Tab controls occupy the top strip in this profile.
                    if horizontal:
                        button = user.GetDlgItem(hwnd, 0x774)
                        bounds = wintypes.RECT()
                        assert button and user.GetWindowRect(button, ctypes.byref(bounds))
                        edge = wintypes.POINT(bounds.left, bounds.top)
                        assert user.ScreenToClient(hwnd, ctypes.byref(edge))
                        # Reserve the New Tab control before the wrap toggle.
                        right_edge = edge.x / scale - 32
                        capacity = int((right_edge - 76) / 212)
                        start, after = 90, right_edge - 5
                    else:
                        capacity = int((client.bottom / scale - 52 - 85) / 30)
                        start, after = 67, 52 + capacity * 30 - 5
                    assert 2 <= capacity < len(urls)
                mouse(0x201, start)
                mouse(0x200, before if gesture == "short" else after)
                if overflow:
                    time.sleep(1.1)
                if gesture == "overflow_back":
                    after = 80 if horizontal else 57
                    mouse(0x200, after)
                    time.sleep(2.0)
                if gesture in ("cancel", "overflow_cancel"):
                    user.SendMessageW(hwnd, 0x100, 27, 1)
                mouse(0x202, before if gesture == "short" else after)
                time.sleep(.25)
            saved = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
            order = [tab["url"] for tab in saved["tabs"]]
            expected = [urls[1],urls[0],urls[2]] if gesture in ("drop","reverse","pins") else urls
            if gesture == "overflow":
                assert order.index(urls[0]) >= capacity, (horizontal, capacity, order.index(urls[0]))
                expected = [url for url in order if url != urls[0]]
                assert expected == urls[1:]
            else:
                assert order == expected, (horizontal, gesture, order, expected)
            assert order[saved["active"]] == urls[0], ("changed active document", saved["active"])


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    for horizontal in (True, False):
        for gesture in ("short","drop","reverse","cancel","pins","boundary","overflow","overflow_back","overflow_cancel"):
            run(str(Path(sys.argv[1]).resolve()), horizontal, gesture, reduced=(gesture=="reverse" or (horizontal and gesture=="overflow")))
    print("Passed: horizontal and sidebar midpoint, release, reverse, Escape, active tab identity, pinned section boundaries, overflow edge scrolling and Escape after scrolling.")
