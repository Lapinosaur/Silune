"""Exercise the horizontal strip on a disposable Windows desktop without moving the cursor."""

import ctypes
import hashlib
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import time

import win32api
import win32gui

from verify_address_line import value
from verify_browser_controls import application, chord
from verify_link_preview import user, wait
from verify_shortcut_badges import focused

TOGGLE = 0x774


def message(hwnd, code, point, scale, keys=0):
    x, y = (round(v * scale) for v in point)
    user.SendMessageW(hwnd, code, keys, (x & 0xFFFF) | ((y & 0xFFFF) << 16))


def prepare(root, titles, reduced):
    folder = Path(root, "AerisPrototype")
    folder.mkdir()
    with sqlite3.connect(folder / "library.sqlite") as db:
        db.executescript("""
          CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
          CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
          INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
          CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
          INSERT INTO workspace_settings VALUES('spaces.buttons',0);
          CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
          INSERT INTO visual_preferences VALUES ('toolbar.left',1),('show.back',0),
              ('show.forward',0),('show.reload',0),('show.extensions',0),('show.bookmarks',0);
        """)
        db.execute(
            "INSERT INTO visual_preferences VALUES('motion.instant',?)", (int(reduced),)
        )
        tabs = [
            {"url": f"http://127.0.0.1:1/rows/{i}", "title": title, "named": True}
            for i, title in enumerate(titles)
        ]
        db.execute(
            "INSERT INTO session VALUES(1,?)",
            (json.dumps({"horizontal": True, "tabs": tabs, "active": 0}),),
        )
    return folder / "library.sqlite"


def setup(hwnd, origin=(0, 0)):
    scale = user.GetDpiForWindow(hwnd) / 96
    win32gui.SetWindowPos(
        hwnd,
        0,
        origin[0] + 100,
        origin[1] + 100,
        round(870 * scale),
        round(620 * scale),
        0x14,
    )
    host = wait(
        lambda: win32gui.FindWindowEx(hwnd, 0, "AerisPageHost", None),
        "web content host",
    )

    def page_top():
        return (
            win32gui.ScreenToClient(hwnd, win32gui.GetWindowRect(host)[:2])[1] / scale
        )

    wait(lambda: page_top() > 40, "horizontal layout loaded")
    return scale, page_top


def natural_width(exe, title):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        prepare(root, [title], False)
        with application(exe, root) as (_, hwnd):
            scale, _ = setup(hwnd)
            # Tab and New Tab are client hit targets. Blank space in the caption drags the window.
            for x in range(78, 554, 2):
                sx, sy = win32gui.ClientToScreen(
                    hwnd, (round(x * scale), round(25 * scale))
                )
                if (
                    user.SendMessageW(
                        hwnd, 0x84, 0, (sx & 0xFFFF) | ((sy & 0xFFFF) << 16)
                    )
                    == 2
                ):
                    return x
            raise AssertionError("No draggable empty space after the lone tab")


def saved_flag(dbfile):
    with sqlite3.connect(dbfile) as db:
        row = db.execute(
            "SELECT value FROM visual_preferences WHERE key='tabs.wrapRows'"
        ).fetchone()
        return None if row is None else row[0]


def active_address(hwnd):
    def visible_edit():
        edit = 0
        while edit := win32gui.FindWindowEx(hwnd, edit, "Edit", None):
            if user.IsWindowVisible(edit):
                return edit

    edit = chord(hwnd, ord("L"), visible_edit)
    addr = value(edit)
    user.PostMessageW(edit, 0x100, 27, 1)
    wait(lambda: not user.IsWindowVisible(edit), "address field closed")
    return addr


def wrapping(exe, reduced):
    titles = [f"Article {i} with a long descriptive title" for i in range(22)]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        db = prepare(root, titles, reduced)
        with application(exe, root) as (_, hwnd):
            scale, page_top = setup(hwnd)
            toggle = wait(lambda: user.GetDlgItem(hwnd, TOGGLE), "wrap toggle")
            wait(lambda: user.IsWindowVisible(toggle), "toggle shown for overflow")

            def move(p):
                message(hwnd, 0x200, p, scale)

            def hover_for(duration):
                # The isolated desktop does not own the real pointer. Keep delivering the
                # intended input while Windows performs its own TrackMouseEvent checks.
                end = time.monotonic() + duration
                while time.monotonic() < end:
                    move((115, 24))
                    time.sleep(0.012)

            move((300, 430))
            time.sleep(0.55)
            collapsed = page_top()
            assert 40 <= collapsed < 80, collapsed
            move((115, 24))
            if reduced:
                assert page_top() >= collapsed + 30, "reduced motion expands on entry"
            wait(lambda: page_top() >= collapsed + 31, "a second row is rendered")
            width = win32gui.GetClientRect(hwnd)[2] / scale
            toggle_x = (
                win32gui.ScreenToClient(hwnd, win32gui.GetWindowRect(toggle)[:2])[0]
                / scale
            )
            first = int((toggle_x - 32 - 76) // 212)
            per_row = int((width - 48) // 212)
            rows_needed = (len(titles) - first + per_row - 1) // per_row
            expanded = collapsed + 32 * rows_needed

            def full_hover():
                move((115, 24))
                return abs(page_top() - expanded) <= 1

            wait(full_hover, "all rows reached their open height")
            move((300, 480))
            time.sleep(0.09)
            assert abs(page_top() - expanded) <= 1, (
                "leave delay",
                collapsed,
                expanded,
                page_top(),
            )
            hover_for(0.4)
            assert abs(page_top() - expanded) <= 1, (
                "re-entry must cancel pending collapse"
            )
            animation = ctypes.c_int()
            user.SystemParametersInfoW(0x1042, 0, ctypes.byref(animation), 0)
            if not reduced and animation.value:
                move((300, 480))
                deadline = time.monotonic() + 2
                while time.monotonic() < deadline:
                    height = page_top()
                    if collapsed + 2 < height < expanded - 2:
                        break
                    time.sleep(0.008)
                else:
                    raise AssertionError(
                        "Expected an intermediate frame while collapsing"
                    )
                move((115, 24))
                at_reentry = page_top()
                assert at_reentry > collapsed + 1, (
                    "re-entry snapped shut",
                    height,
                    at_reentry,
                    collapsed,
                )
                wait(full_hover, "reversal reached the expanded height")
            # A click at the first favicon of row two selects a real tab beyond row one.
            for code in (0x201, 0x202):
                message(hwnd, code, (27, 56), scale, keys=int(code == 0x201))
            selected = active_address(hwnd)
            index = int(selected.rstrip("/").split("/")[-1])
            assert index == first, ("first tab in the second row", first, selected)
            move((300, 480))
            wait(
                lambda: abs(page_top() - collapsed) <= 1,
                "strip returned to a single row",
            )
            user.SendMessageW(toggle, 0xF5, 0, 0)
            wait(lambda: saved_flag(db) == 0, "disabled rows stored")
            move((115, 24))
            time.sleep(0.45)
            assert abs(page_top() - collapsed) <= 1, "opt-out retains a single row"
        with application(exe, root) as (_, hwnd):
            scale, page_top = setup(hwnd)
            toggle = wait(lambda: user.GetDlgItem(hwnd, TOGGLE), "restored toggle")
            message(hwnd, 0x200, (115, 24), scale)
            time.sleep(0.5)
            assert abs(page_top() - collapsed) <= 1 and saved_flag(db) == 0
            user.PostMessageW(hwnd, 0x100, 0x75, 1)
            wait(lambda: focused(hwnd, toggle), "F6 reaches the wrapping control")
            user.PostMessageW(toggle, 0x100, 0x20, 1)
            user.PostMessageW(toggle, 0x101, 0x20, 0xC0000001)
            wait(lambda: saved_flag(db) == 1, "Space re-enables wrapping")
            message(hwnd, 0x200, (115, 24), scale)
            wait(
                lambda: page_top() > collapsed + 30,
                "toggle restores rows on next launch",
            )
            message(hwnd, 0x200, (300, 480), scale)
            time.sleep(0.52)
            assert page_top() > collapsed + 30, (
                "focused strip stays open after pointer leave"
            )
            user.PostMessageW(toggle, 0x100, 0x1B, 1)
            wait(
                lambda: abs(page_top() - collapsed) <= 1,
                "Escape returns focus and closes rows",
            )
    return {
        "reduced_motion": reduced,
        "collapsed_dip": collapsed,
        "expanded_dip": expanded,
        "second_row_tab": index,
    }


def cross_row_drag(exe, target_index):
    titles = [f"Article {i} with a long descriptive title" for i in range(22)]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        dbfile = prepare(root, titles, True)
        with application(exe, root) as (_, hwnd):
            scale, page_top = setup(hwnd)
            message(hwnd, 0x200, (105, 24), scale)
            wait(lambda: page_top() > 82, "rows shown before grabbing the tab")
            message(hwnd, 0x201, (105, 24), scale, 1)
            # Pass the midpoint of the first tab on the second row, then release.
            message(hwnd, 0x200, (145, 56), scale, 1)
            message(hwnd, 0x202, (145, 56), scale)
        with sqlite3.connect(dbfile) as db:
            state = json.loads(
                db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
            )
        order = [int(tab["url"].rstrip("/").split("/")[-1]) for tab in state["tabs"]]
        expected = list(range(1, len(titles)))
        expected.insert(target_index, 0)
        assert order == expected, (order, expected)
        assert order[state["active"]] == 0


def painted_rows(exe):
    from verify_tab_icons import captured, favicon, pink

    titles = [f"Article {i} with a long descriptive title" for i in range(16)]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        dbfile = prepare(root, titles, True)
        png = favicon()
        with sqlite3.connect(dbfile) as db:
            db.execute("""CREATE TABLE tab_icons(store INTEGER,origin TEXT,path TEXT,
                     dark INTEGER,fingerprint BLOB,icon BLOB,PRIMARY KEY(store,origin,path,dark))""")
            db.execute(
                "INSERT INTO tab_icons VALUES(1,'http://127.0.0.1:1','/',0,?,?)",
                (hashlib.sha256(png).digest(), png),
            )
        with application(exe, root) as (_, hwnd):
            origin = win32api.EnumDisplayMonitors()[-1][2][:2]
            scale, page_top = setup(hwnd, origin)
            message(hwnd, 0x200, (200, 460), scale)
            time.sleep(0.55)

            def icons(image, y):
                return int(
                    pink(image[round((y - 10) * scale) : round((y + 10) * scale)]).sum()
                )

            before = captured(hwnd, False, lambda f: icons(f, 26) > 30)
            assert icons(before, 58) == 0, (
                "second row hidden when the strip is collapsed"
            )
            message(hwnd, 0x200, (110, 24), scale)
            wait(lambda: page_top() >= 82, "expanded content host")
            after = captured(hwnd, False, lambda f: icons(f, 58) > 30)
            message(hwnd, 0x200, (200, 460), scale)
            wait(lambda: page_top() < 80, "collapsed content host")
            captured(hwnd, False, lambda f: icons(f, 26) > 30 and icons(f, 58) == 0)
            return {
                "first_row_favicon_pixels": icons(before, 26),
                "second_row_favicon_pixels": icons(after, 58),
            }


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    executable = str(Path(sys.argv[1]).resolve())
    if "--pixels" in sys.argv[2:]:
        print(json.dumps(painted_rows(executable)))
        sys.exit(0)
    short = natural_width(executable, "A")
    long = natural_width(
        executable, "A long descriptive article about typography and reading"
    )
    assert long >= short + 45, ("capsules fit their titles", short, long)
    runs = [wrapping(executable, m) for m in (False, True)]
    cross_row_drag(executable, runs[-1]["second_row_tab"])
    print(
        json.dumps(
            {
                "single_tab_ends": [short, long],
                "wrapping": runs,
                "cross_row_drag_preserves_identity": True,
            },
            indent=2,
        )
    )
