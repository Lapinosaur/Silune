"""Verify Space reordering and bulk tab-group controls in the native footer menu."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import urllib.request
from urllib.error import URLError
import subprocess
import win32api
import win32gui
import sys
from tempfile import TemporaryDirectory

from verify_browser_privacy import close_window
from verify_link_preview import user, windows, wait
from verify_profile_clearing import menu



def run(executable):
    with TemporaryDirectory(ignore_cleanup_errors=True) as folder:
        profile = Path(folder) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                INSERT INTO spaces VALUES(1,1,'Home',NULL),(2,1,'Work',NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces',1),('spaces.buttons',1);
            """)
            state = {"space": 1, "side_width": 232, "tabs": [
                {"url": "aeris://scroll", "group": "Read"}, {"url": "aeris://start", "group": "Write"}
            ]}
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
            db.commit()
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            env = dict(os.environ, LOCALAPPDATA=folder, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
            app = subprocess.Popen([executable], env=env)
            def loaded():
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list", timeout=1) as response:
                        return any("Scroll test" in target.get("title", "") for target in json.load(response))
                except (OSError, URLError):
                    return False
            try:
                hwnd = wait(lambda: next(iter(windows(app.pid, "AerisPrototypeWindow")), None), "browser")
                wait(loaded, "restored Scroll test tab")
                def popup(x):
                    rect = wintypes.RECT()
                    user.GetClientRect(hwnd, ctypes.byref(rect))
                    scale = user.GetDpiForWindow(hwnd) / 96
                    point = (rect.bottom - round(58 * scale)) << 16 | round(x * scale)
                    user.PostMessageW(hwnd, 0x201, 1, point)
                    user.PostMessageW(hwnd, 0x202, 0, point)
                def order():
                    return [r[0] for r in db.execute("SELECT id FROM ordered_spaces WHERE profile=1 ORDER BY position,id")]
                def folded():
                    return set(json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]).get("folded", []))
                popup(102)
                assert not menu(app.pid, hwnd, "Unfold All Groups", choose=False)
                menu(app.pid, hwnd, "Fold All Groups")
                wait(lambda: folded() == {"Read", "Write"}, "groups folded")
                popup(102)
                assert not menu(app.pid, hwnd, "Fold All Groups", choose=False)
                menu(app.pid, hwnd, "Unfold All Groups")
                wait(lambda: not folded(), "groups unfolded")
                popup(102)
                menu(app.pid, hwnd, "Move Right")
                wait(lambda: order() == [2, 1], "moved right")
                popup(130)
                menu(app.pid, hwnd, "Move Left")
                wait(lambda: order() == [1, 2], "moved left")
                # A full Space picker must remain on screen and let the keyboard
                # reveal rows beyond the initial viewport.
                db.executemany(
                    "INSERT INTO spaces VALUES(?,1,?,NULL)",
                    [(i, f"Space {i}") for i in range(3, 83)],
                )
                db.commit()
                popup(102)
                listing = wait(lambda: next(iter(windows(app.pid, "#32768")), None), "long Space menu")
                handle = user.SendMessageW(listing, 0x1E1, 0, 0)
                assert user.GetMenuItemCount(handle) > 80
                window = win32gui.GetWindowRect(listing)
                monitor = win32api.GetMonitorInfo(win32api.MonitorFromWindow(listing, 2))["Work"]
                assert monitor[0] <= window[0] < window[2] <= monitor[2], (window, monitor)
                assert monitor[1] <= window[1] < window[3] <= monitor[3], (window, monitor)

                point = wintypes.POINT(window[0] + 80, window[1] + 100)
                def item_at_point():
                    return user.MenuItemFromPoint(0, handle, point)

                initial = item_at_point()
                assert 0 <= initial < 10
                # From an unselected menu, Up wraps to the last enabled command.
                user.PostMessageW(listing, 0x100, 0x26, 1)
                wait(lambda: item_at_point() > 60, "keyboard scrolled to final rows")
                user.PostMessageW(listing, 0x100, 0x28, 1)
                wait(lambda: item_at_point() == initial, "keyboard scrolled to start")
                user.PostMessageW(listing, 0x100, 27, 1)
                wait(lambda: not windows(app.pid, "#32768"), "cancel long menu")

            finally:
                close_window(app)
        return {"fold_all": True, "unfold_all": True, "disabled_commands": True, "long_menu_scroll_and_work_area": True, "move_space_both_directions": True}


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
