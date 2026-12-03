"""Exercise the owned Folder Peek list with a disposable session and the real Windows pointer."""

import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import sqlite3
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from io import BytesIO
from urllib.parse import urlsplit
from PIL import Image

import win32api
import win32gui
import win32process
from verify_browser_controls import application
from verify_document_pip import foreground
from verify_link_preview import user, wait, windows


class Articles(BaseHTTPRequestHandler):
    visible_path = None

    def do_GET(self):
        if self.path.startswith("/visible?"):
            Articles.visible_path = self.path.split("?", 1)[1]
            self.send_response(204)
            self.end_headers()
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(
            b"<!doctype html><title>Research notes</title><textarea autofocus>Notes</textarea>"
            b"<script>function report(){if(!document.hidden)fetch('/visible?'+location.pathname)}"
            b"document.addEventListener('visibilitychange',report);report()</script>"
        )

    def log_message(self, *_):
        pass


class DesktopPointer:
    """Leave the interactive desktop alone if another person resumes using it."""

    class LastInput(ctypes.Structure):
        _fields_ = [("size", wintypes.UINT), ("tick", wintypes.DWORD)]

    def __init__(self):
        self.start = self.position = win32api.GetCursorPos()

    @classmethod
    def idle_seconds(cls):
        state = cls.LastInput(ctypes.sizeof(cls.LastInput), 0)
        assert user.GetLastInputInfo(ctypes.byref(state))
        return ((win32api.GetTickCount() - state.tick) & 0xFFFFFFFF) / 1000

    def check(self, owner):
        if win32gui.GetForegroundWindow() != owner or win32api.GetCursorPos() != self.position:
            raise InterruptedError("Physical pointer or foreground window changed during the fixture")

    def point(self, owner, position):
        self.check(owner)
        win32api.SetCursorPos(position)
        self.position = position

    def click(self, owner, row=None, index=None):
        self.check(owner)
        hit = win32gui.WindowFromPoint(self.position)
        assert hit == row if row else win32gui.GetAncestor(hit, 2) == owner
        win32api.mouse_event(2, 0, 0, 0, 0)
        try:
            if row:
                wait(lambda: user.SendMessageW(row, 0x188, 0, 0) == index,
                     "pressed list row is selected before release")
        finally:
            win32api.mouse_event(4, 0, 0, 0, 0)

    def restore(self):
        if win32api.GetCursorPos() == self.position:
            win32api.SetCursorPos(self.start)


def options(path, base, right):
    count = 15
    with sqlite3.connect(path) as db:
        db.executescript("""
          CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
          CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
          INSERT INTO desktop_settings VALUES('welcome_complete',1);
          CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
          INSERT INTO workspace_settings VALUES('pins.list',1),('pins.folderPeek',1);
          CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
          CREATE TABLE space_exchange(space INTEGER PRIMARY KEY,extras TEXT NOT NULL);
          CREATE TABLE pin_exchange(pin INTEGER PRIMARY KEY,attributes TEXT NOT NULL);
          CREATE TABLE tab_icons(store INTEGER NOT NULL,origin TEXT NOT NULL,path TEXT NOT NULL,dark INTEGER NOT NULL,fingerprint BLOB NOT NULL,icon BLOB NOT NULL,PRIMARY KEY(store,origin,path,dark));
          CREATE TABLE pins(id INTEGER PRIMARY KEY AUTOINCREMENT,space INTEGER NOT NULL,home TEXT NOT NULL);
        """)
        db.execute(
            "INSERT INTO visual_preferences VALUES('tabs.layout',?)", [int(right)]
        )
        parsed = urlsplit(base)
        data = BytesIO()
        Image.new("RGBA", (32, 32), "#932fea").save(data, "PNG")
        icon = data.getvalue()
        db.execute(
            "INSERT INTO tab_icons VALUES(1,?,?,1,?,?)",
            (
                f"{parsed.scheme}://{parsed.netloc}",
                parsed.path + "0",
                hashlib.sha256(icon).digest(),
                icon,
            ),
        )
        folders = [
            dict(id="notes", name="Research notes"),
            dict(id="child", name="Hidden subfolder", parent="notes"),
            dict(id="feed", name="News feed", feed=base + "rss"),
        ]
        db.execute(
            "INSERT INTO space_exchange VALUES(1,?)",
            [json.dumps(dict(folders=folders))],
        )
        tabs = []
        for n in range(count + 3):
            url = base + str(n)
            folder = "child" if n == count else "feed" if n == count + 1 else "notes"
            db.execute("INSERT INTO pins VALUES(?,1,?)", (n + 1, url))
            db.execute(
                "INSERT INTO pin_exchange VALUES(?,?)",
                (
                    n + 1,
                    json.dumps(dict(listed=True, folder=folder, shared=n == count + 2)),
                ),
            )
            tabs.append(
                dict(
                    url=url,
                    title=f"Paper {n:02}",
                    named=True,
                    pinned=True,
                    pin_id=n + 1,
                )
            )
        state = dict(
            tabs=tabs,
            active=3,
            folded=["pin-folder:notes", "pin-folder:feed"],
            side_width=232,
        )
        db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
    return count


def focus(owner):
    class Info(ctypes.Structure):
        _fields_ = [
            ("size", wintypes.DWORD),
            ("flags", wintypes.DWORD),
            *[
                (name, wintypes.HWND)
                for name in ("active", "focus", "capture", "menu", "move", "caret")
            ],
            ("area", wintypes.RECT),
        ]

    state = Info()
    state.size = ctypes.sizeof(state)
    thread = win32process.GetWindowThreadProcessId(owner)[0]
    assert user.GetGUIThreadInfo(thread, ctypes.byref(state))
    return state.focus


def run(exe, base, right, pointer):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        store = Path(root) / "AerisPrototype"
        store.mkdir()
        database = store / "library.sqlite"
        count = options(database, base, right)
        checks = {}
        with application(exe, root) as (process, owner):
            wait(lambda: foreground(owner), "fixture foreground")
            wait(lambda: windows(process.pid, "AerisPageHost", owner), "fixture page")
            scale = user.GetDpiForWindow(owner) / 96
            left, top = win32gui.ClientToScreen(owner, (0, 0))
            width, height = win32gui.GetClientRect(owner)[2:]

            def pt(x, y):
                return (left + round(x * scale), top + round(y * scale))

            direction = (width / scale - 80) if right else 65
            head = pt(direction, 65)
            away = pt(width / scale / 2, height / scale / 2)

            def point(p):
                pointer.point(owner, p)

            def popup():
                return next(iter(windows(process.pid, "SiluneFolderPeek")), None)

            def open_list():
                point(away)
                time.sleep(0.10)
                point(head)
                start = time.monotonic()
                time.sleep(0.23)
                assert not popup(), "popup opened before the dwell"
                def awaiting_dwell():
                    pointer.check(owner)
                    return popup()

                handle = wait(awaiting_dwell, "dwell opens list")
                assert time.monotonic() - start >= 0.43
                return handle

            point(away)
            time.sleep(0.6)
            pointer.click(owner)
            time.sleep(0.15)
            before = focus(owner)
            panel = open_list()
            assert (
                win32gui.GetForegroundWindow() == owner
                and win32gui.GetWindow(panel, 4) == owner
            )
            assert win32gui.GetWindowLong(panel, -20) & 0x08000000
            assert before and before == focus(owner)
            listing = user.GetDlgItem(panel, 2)
            assert (
                listing
                and win32gui.GetWindowText(user.GetDlgItem(panel, 1))
                == "Research notes"
            )
            assert user.SendMessageW(listing, 0x18B, 0, 0) == count
            labels = []
            for i in range(count):
                buf = ctypes.create_unicode_buffer(256)
                user.SendMessageW(listing, 0x189, i, buf)
                labels.append(buf.value)
            assert labels[0] == "Paper 03" and set(labels) == {
                f"Paper {n:02}" for n in range(count)
            }, labels
            assert user.SendMessageW(
                listing, 0x199, labels.index("Paper 00"), 0
            ) not in (0, -1), "cached native favicon"
            checks["cached_icon_available_in_native_row"] = True
            bounds = win32gui.GetWindowRect(panel)
            assert abs((bounds[2] - bounds[0]) / scale - 240) <= 1.5
            assert bounds[2] < head[0] if right else bounds[0] > head[0]
            assert abs((win32gui.GetClientRect(listing)[3] / scale) - 312) < 2
            checks.update(
                dwell_and_nonactivating_owned_window=True,
                title_and_direct_pages_only=True,
                active_page_first=True,
                opens_on_page_side=True,
                twelve_visible_rows=True,
            )
            point(away)
            time.sleep(0.15)
            assert popup() == panel
            inside = win32gui.ClientToScreen(listing, (20, 15))
            point(inside)
            time.sleep(0.45)
            assert popup() == panel
            point(away)
            wait(lambda: not popup(), "leaving both heading and list dismisses")
            checks["crossing_grace_and_exit"] = True
            point(pt(direction, 125))
            time.sleep(0.7)
            assert not popup(), "live folders never open a peek"
            checks["live_and_shared_pins_excluded"] = True
            panel = open_list()
            assert win32gui.GetForegroundWindow() == owner
            pointer.check(owner)
            win32api.keybd_event(ord("Q"), 0, 0, 0)
            win32api.keybd_event(ord("Q"), 0, 2, 0)
            wait(lambda: not popup(), "key in the focused window dismisses")
            checks["outside_key_dismisses"] = True
            panel = open_list()
            point(away)
            assert win32gui.GetForegroundWindow() == owner
            start = time.monotonic()
            pointer.click(owner)
            wait(lambda: not popup(), "outside click dismisses")
            elapsed = round((time.monotonic() - start) * 1000)
            assert elapsed < 300, f"click took {elapsed} ms to dismiss"
            checks["outside_click_ms"] = elapsed
            checks["outside_click_dismisses"] = True
            panel = open_list()
            listing = user.GetDlgItem(panel, 2)
            inside = win32gui.ClientToScreen(
                listing, (int(22 * scale), int(286 * scale))
            )
            point(inside)
            user.PostMessageW(
                listing,
                0x20A,
                (-120 << 16) & 0xFFFFFFFF,
                (inside[1] << 16) | (inside[0] & 65535),
            )
            wait(
                lambda: user.SendMessageW(listing, 0x18E, 0, 0) > 0,
                "scroll hidden rows",
            )
            last_y = round((12 * 26 - 13) * scale)
            index = (
                user.SendMessageW(listing, 0x1A9, 0, (last_y << 16) | int(25 * scale))
                & 65535
            )
            assert index >= 12 and index < count
            expected = int(labels[index].split()[-1])
            point(win32gui.ClientToScreen(listing, (int(25 * scale), last_y)))
            Articles.visible_path = None
            pointer.click(owner, listing, index)
            wait(lambda: not popup(), "choose a page")
            wait(lambda: Articles.visible_path == urlsplit(base + str(expected)).path,
                 "selected page is visible in WebView2")
            checks["selected_page_visible_in_webview2"] = True
            checks["scroll_and_choose_last_rows"] = True
        with sqlite3.connect(database) as db:
            state = json.loads(
                db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
            )
            assert state["tabs"][state["active"]]["url"] == base + str(expected), state[
                "active"
            ]
            assert "pin-folder:notes" in state["folded"]
        checks["click_activates_target_without_unfolding"] = True
        if not right:
            with sqlite3.connect(database) as db:
                db.execute("DELETE FROM workspace_settings WHERE key='pins.folderPeek'")
            with application(exe, root) as (process, owner):
                wait(lambda: foreground(owner), "reopened fixture foreground")
                origin = win32gui.ClientToScreen(owner, (0, 0))
                point((origin[0] + round(80 * scale), origin[1] + round(40 * scale)))
                time.sleep(0.20)
                point((origin[0] + round(80 * scale), origin[1] + round(65 * scale)))
                time.sleep(0.85)
                assert not windows(process.pid, "SiluneFolderPeek")
            checks["fresh_preference_defaults_off"] = True
        return checks


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--layout", choices=("left", "right"), help="Exercise one sidebar position")
    args = parser.parse_args()
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    exe = args.executable.resolve()
    if DesktopPointer.idle_seconds() < 4:
        raise SystemExit("The interactive desktop is receiving input. Retry during an idle interval.")
    pointer = DesktopPointer()
    try:
        with ThreadingHTTPServer(("127.0.0.1", 0), Articles) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                address = f"http://127.0.0.1:{server.server_port}/paper/"
                results = {
                    key: run(exe, address, right, pointer)
                    for key, right in (("left", False), ("right", True))
                    if args.layout is None or key == args.layout
                }
            finally:
                server.shutdown()
    finally:
        pointer.restore()
    print(
        json.dumps(
            {
                "executable_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
                "layouts": results,
            },
            indent=2,
        )
    )
