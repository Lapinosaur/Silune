"""Exercise reorder, cancellation and cross-process tab drops on a private Windows desktop."""

import ctypes
import json
import os
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

import win32api
import win32gui
import win32process

from verify_browser_controls import application
from verify_link_preview import user, wait, windows


def browser_windows():
    handles = []

    def visit(hwnd, _):
        if win32gui.GetClassName(
            hwnd
        ) == "AerisPrototypeWindow" and win32gui.IsWindowVisible(hwnd):
            handles.append(hwnd)
        return True

    win32gui.EnumWindows(visit, None)
    return handles


def gesture(
    exe,
    horizontal,
    single=False,
    background=False,
    far_edge=False,
    count=3,
    origin=(0, 0),
):
    urls = ["aeris://history", "aeris://bookmarks", "aeris://downloads"]
    urls.extend(f"http://127.0.0.1:1/fixture/{i}" for i in range(3, count))
    if single:
        urls = urls[:1]
    active = int(background)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        folder = Path(root) / "AerisPrototype"
        folder.mkdir()
        with sqlite3.connect(folder / "library.sqlite", timeout=8) as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('toolbar.left',0);
            """)
            state = {
                "horizontal": horizontal,
                "active": active,
                "tabs": [
                    {"url": url, "title": f"Named tab {n}", "named": True}
                    for n, url in enumerate(urls)
                ],
            }
            db.execute("INSERT INTO session VALUES(1,?)", (json.dumps(state),))
            db.commit()
            with application(exe, root) as (proc, source):
                existing = set(browser_windows())
                scale = user.GetDpiForWindow(source) / 96
                user.SetWindowPos(
                    source,
                    0,
                    origin[0] + 250,
                    origin[1] + 180,
                    round(1050 * scale),
                    round(640 * scale),
                    0x14,
                )
                wait(
                    lambda: win32gui.FindWindowEx(source, 0, "Edit", None),
                    "address field",
                )
                time.sleep(0.65)
                start = (90, 24) if horizontal else (70, 67)
                outside = (170, -70) if horizontal else (-80, 67)
                if far_edge:
                    right, bottom = win32gui.GetClientRect(source)[2:]
                    outside = (
                        (170, bottom / scale + 70)
                        if horizontal
                        else (right / scale + 80, 67)
                    )

                def mouse(message, point):
                    x, y = [round(v * scale) & 0xFFFF for v in point]
                    user.SendMessageW(
                        source, message, int(message != 0x202), x | (y << 16)
                    )

                def pull():
                    mouse(0x201, start)
                    mouse(0x200, outside)
                    return wait(
                        lambda: windows(proc.pid, "SiluneDraggedTab"),
                        "detached preview",
                    )

                card = pull()[0]
                drop_y = win32gui.ClientToScreen(
                    source, (0, round(outside[1] * scale))
                )[1]
                wait(
                    lambda: abs(
                        win32gui.GetWindowRect(card)[1] - (drop_y - round(16 * scale))
                    )
                    <= 2,
                    "floating preview catches up to the pointer",
                )
                user.SendMessageW(source, 0x100, 27, 1)
                mouse(0x202, outside)
                wait(
                    lambda: not windows(proc.pid, "SiluneDraggedTab"),
                    "preview dismissed",
                )
                assert set(browser_windows()) == existing
                pull()
                mouse(0x200, start)
                wait(
                    lambda: not windows(proc.pid, "SiluneDraggedTab"),
                    "reattached inside strip",
                )
                mouse(0x202, start)
                assert set(browser_windows()) == existing
                if horizontal and not single and not far_edge:
                    db.execute("""CREATE TRIGGER reject_transfer BEFORE INSERT ON session
                        WHEN NEW.id!=1 BEGIN SELECT RAISE(ABORT,'fixture rejects destination'); END""")
                    db.commit()
                    pull()
                    mouse(0x202, outside)
                    wait(
                        lambda: not windows(proc.pid, "SiluneDraggedTab"),
                        "failed transfer released preview",
                    )
                    wait(
                        lambda: set(browser_windows()) == existing,
                        "failed transfer closed provisional window",
                    )
                    db.execute("DROP TRIGGER reject_transfer")
                    db.commit()
                pull()
                mouse(0x202, outside)
                target = wait(
                    lambda: next(iter(set(browser_windows()) - existing), None),
                    "new full browser window",
                )
                try:
                    assert win32process.GetWindowThreadProcessId(target)[1] != proc.pid
                    dx, dy = win32gui.ClientToScreen(
                        source, tuple(round(v * scale) for v in outside)
                    )
                    work = win32api.GetMonitorInfo(
                        win32api.MonitorFromPoint((dx, dy), 2)
                    )["Work"]
                    bounds = win32gui.GetWindowRect(target)
                    assert (
                        work[0] <= bounds[0] < bounds[2] <= work[2]
                        and work[1] <= bounds[1] < bounds[3] <= work[3]
                    ), (bounds, work)

                    def snapshot():
                        states = {
                            i: json.loads(raw)
                            for i, raw in db.execute("SELECT id,state FROM session")
                        }
                        if 2 not in states or any(
                            t["url"] == urls[0] for t in states[1]["tabs"]
                        ):
                            return None
                        return states

                    saved = wait(snapshot, "destination ready and source switched")
                    src, dst = saved[1], saved[2]
                    assert [t["url"] for t in dst["tabs"]] == [urls[0]], dst
                    assert (
                        dst["tabs"][0]["title"] == "Named tab 0"
                        and dst["tabs"][0]["named"]
                    )
                    if single:
                        wait(
                            lambda: not user.IsWindow(source),
                            "last tab closed the source",
                        )
                        assert src["tabs"] == [], src
                    else:
                        assert src["tabs"][src["active"]]["url"] == urls[1], src
                        assert len(src["tabs"]) == len(urls) - 1
                    assert (
                        dst["horizontal"] == horizontal and dst["space"] == src["space"]
                    )
                    if not single and not far_edge:
                        return_to_window(db, source, target, scale, horizontal, urls)
                finally:
                    user.PostMessageW(target, 0x10, 0, 0)
                    wait(lambda: not user.IsWindow(target), "detached window closed")
                if single:

                    def startup_session():
                        item = db.execute(
                            "SELECT state FROM session WHERE id=1"
                        ).fetchone()
                        return (
                            item
                            and [t["url"] for t in json.loads(item[0])["tabs"]] == urls
                        )

                    wait(startup_session, "next launch restores the surviving window")


def peer_drag(
    receiver, sender, scale, horizontal, *, held=None, origin=(0, 0), drop=None
):
    # Expose the first row of both strips even on one monitor.
    z_order = -1 if held is not None else 0
    win32gui.SetWindowPos(
        receiver,
        z_order,
        origin[0],
        origin[1] + 40,
        round(850 * scale),
        round(560 * scale),
        0x10,
    )
    win32gui.SetWindowPos(
        sender,
        z_order,
        origin[0] + round(470 * scale),
        origin[1] + 80,
        round(850 * scale),
        round(560 * scale),
        0x10,
    )
    start = (90, 24) if horizontal else (70, 67)
    drop = drop or ((95, 24) if horizontal else (70, 60))
    screen = win32gui.ClientToScreen(receiver, tuple(round(v * scale) for v in drop))
    outside = win32gui.ScreenToClient(sender, screen)

    def send_drag():
        for message, (x, y) in [
            (0x201, tuple(round(v * scale) for v in start)),
            (0x200, outside),
            (0x202, outside),
        ]:
            if message == 0x202 and held is not None:
                held()
            user.SendMessageW(
                sender,
                message,
                int(message != 0x202),
                (x & 0xFFFF) | ((y & 0xFFFF) << 16),
            )

    return send_drag


def detachment_sensitivity(exe):
    from verify_background_picker import activate
    from verify_shortcut_badges import ThreadInfo

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        directory = Path(root) / "AerisPrototype"
        directory.mkdir()
        with sqlite3.connect(directory / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                (
                    json.dumps(
                        {
                            "horizontal": False,
                            "active": 0,
                            "tabs": [{"url": "aeris://history", "title": "History"}],
                        }
                    ),
                ),
            )
            db.commit()
            for firm in (False, True):
                with application(exe, root) as (proc, hwnd):
                    wait(lambda: win32gui.FindWindowEx(hwnd, 0, "Edit", None), "ready")
                    scale = user.GetDpiForWindow(hwnd) / 96

                    # Allow initial session restoration and WebView focus messages to settle.
                    time.sleep(0.65)

                    def pull(distance, expected):
                        for msg, x in [(0x201, 70), (0x200, -distance)]:
                            user.SendMessageW(
                                hwnd,
                                msg,
                                1,
                                (round(x * scale) & 0xFFFF) | (round(67 * scale) << 16),
                            )
                        if expected:
                            wait(
                                lambda: windows(proc.pid, "SiluneDraggedTab"),
                                "sensitivity preview appears",
                            )
                        else:
                            time.sleep(0.2)
                        shown = bool(windows(proc.pid, "SiluneDraggedTab"))
                        user.SendMessageW(hwnd, 0x100, 27, 1)
                        user.SendMessageW(hwnd, 0x202, 0, 0)
                        return shown

                    assert pull(14, not firm) != firm, ("detachment threshold", firm)
                    assert pull(30, True), ("full pull", firm)
                    activate(hwnd, "Tab detachment sensitivity")
                    popup = wait(
                        lambda: next(iter(windows(proc.pid, "#32768")), None),
                        "sensitivity menu",
                    )
                    menu = user.SendMessageW(popup, 0x1E1, 0, 0)
                    assert user.GetMenuItemCount(menu) == 2
                    assert user.GetMenuState(menu, int(firm), 0x400) & 8
                    if not firm:
                        user.SendMessageW(popup, 0x1E5, 1, 0)
                        user.PostMessageW(popup, 0x100, 13, 1)
                        wait(
                            lambda: db.execute(
                                "SELECT value FROM visual_preferences WHERE key='tabs.firmDetach'"
                            ).fetchone()
                            == (1,),
                            "firm setting saved",
                        )
                    else:
                        user.PostMessageW(popup, 0x100, 27, 1)
                    wait(
                        lambda: not windows(proc.pid, "#32768"),
                        "sensitivity menu closed",
                    )
                    edit = user.GetDlgItem(hwnd, 380)
                    x, y = win32gui.ScreenToClient(
                        hwnd, win32gui.ClientToScreen(edit, (0, 0))
                    )
                    # Reach the chip in the first settings row relative to the search field.
                    x += round(210 * scale)
                    y += round(105 * scale)
                    info = ThreadInfo()
                    info.size = ctypes.sizeof(info)

                    def capture_owner():
                        assert user.GetGUIThreadInfo(
                            user.GetWindowThreadProcessId(hwnd, None),
                            ctypes.byref(info),
                        )
                        return info.capture

                    user.SendMessageW(hwnd, 0x201, 1, x | (y << 16))
                    assert capture_owner() == hwnd, "the demo captures its own drag"
                    user.SendMessageW(
                        hwnd, 0x200, 1, (x + round(40 * scale)) | (y << 16)
                    )
                    assert not windows(proc.pid, "SiluneDraggedTab")
                    user.SendMessageW(
                        hwnd, 0x202, 0, (x + round(40 * scale)) | (y << 16)
                    )
                    assert capture_owner() != hwnd and not windows(proc.pid, "#32768")


def exercise_busy_destination(receiver, sender, scale):
    # Both windows were created in this fixture's temporary profile.
    monitors = win32api.EnumDisplayMonitors()
    left, top = monitors[0][2][:2]
    rx, ry = monitors[-1][2][:2]
    if len(monitors) == 1:
        rx += 500
    for window, x, y in [(sender, left + 30, top + 120), (receiver, rx + 70, ry + 80)]:
        win32gui.SetWindowPos(
            window, -1, x, y, round(850 * scale), round(560 * scale), 0x10
        )
    target_point = win32gui.ScreenToClient(
        sender,
        win32gui.ClientToScreen(receiver, (round(140 * scale), round(24 * scale))),
    )
    start = (round(90 * scale), round(24 * scale))

    def mouse(msg, xy):
        x, y = xy
        user.SendMessageW(sender, msg, 1, (x & 0xFFFF) | ((y & 0xFFFF) << 16))

    kernel = ctypes.windll.kernel32
    kernel.OpenThread.restype = ctypes.c_void_p
    tid, peer_pid = win32process.GetWindowThreadProcessId(receiver)
    assert peer_pid != win32process.GetWindowThreadProcessId(sender)[1]
    thread = ctypes.c_void_p(kernel.OpenThread(2, False, tid))
    assert thread.value
    try:
        mouse(0x201, start)
        assert kernel.SuspendThread(thread) != -1
        restored = threading.Event()

        def resume():
            kernel.ResumeThread(thread)
            restored.set()

        guard = threading.Timer(2.5, resume)
        guard.start()
        try:
            for _ in range(12):
                mouse(0x200, target_point)
                mouse(0x200, start)
            mouse(0x200, target_point)
            sender_pid = win32process.GetWindowThreadProcessId(sender)[1]

            def card_notice():
                cards = windows(sender_pid, "SiluneDraggedTab")
                return win32gui.GetWindowText(cards[0]) if cards else None

            wait(
                lambda: card_notice() == "Window busy",
                "nonblocking feedback for a stalled window",
            )
            assert not restored.is_set(), (
                "the destination blocked input in the source window"
            )
        finally:
            guard.cancel()
            guard.join()
            if not restored.is_set():
                resume()
        wait(
            lambda: card_notice() == "",
            "the same hover recovered when the receiver resumed",
        )
        user.SendMessageW(sender, 0x100, 27, 1)
        mouse(0x202, start)
    finally:
        kernel.CloseHandle(thread)


def return_to_window(db, receiver, sender, scale, horizontal, urls):
    if horizontal:
        exercise_busy_destination(receiver, sender, scale)
    send_drag = peer_drag(receiver, sender, scale, horizontal)
    windows_before = set(browser_windows())
    if horizontal:
        db.execute("""CREATE TRIGGER reject_peer BEFORE INSERT ON session WHEN NEW.id=1
                      BEGIN SELECT RAISE(ABORT,'fixture rejects incoming tab'); END""")
        db.commit()
        send_drag()
        pid = win32process.GetWindowThreadProcessId(sender)[1]
        wait(
            lambda: not windows(pid, "SiluneDraggedTab"),
            "peer write failure kept the source",
        )
        assert set(browser_windows()) == windows_before
        db.execute("DROP TRIGGER reject_peer")
        db.commit()

    send_drag()
    wait(
        lambda: not user.IsWindow(sender),
        "last tab joined existing window and closed source",
    )
    assert set(browser_windows()) == windows_before - {sender}
    state = json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
    assert [t["url"] for t in state["tabs"]] == urls, state
    assert state["active"] == 0 and state["tabs"][0]["title"] == "Named tab 0", state


def private_web_tab(exe, join_sibling=False):
    visits = []
    positions = []

    class Fixture(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/video":
                visits.append(self.headers.get("Cookie", ""))
            if self.path.startswith("/at/"):
                positions.append(self.path)
            body = b"<title>Private tab</title><body style='height:3000px'>Private page</body>"
            if self.path == "/video":
                visit = len(visits)
                script = ("scrollTo(0,720);" if visit == 1 else "") + (
                    "const timer=setInterval(()=>{if(scrollY===720){clearInterval(timer);"
                    f"fetch('/at/{visit}/720');" + "}},30);"
                )
                body += f"<script>addEventListener('load',()=>{{{script}}})</script>".encode()

            self.send_response(200)
            self.send_header("Cache-Control", "no-store")
            self.send_header(
                "Set-Cookie", "tab_fixture=present; HttpOnly; SameSite=Lax"
            )
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    with (
        ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        target = None
        try:
            private_temp = Path(root) / "temp"
            private_temp.mkdir()
            with (
                patch.dict(os.environ, TEMP=str(private_temp), TMP=str(private_temp)),
                application(
                    exe,
                    root,
                    "--private",
                    "--open-full",
                    f"http://127.0.0.1:{server.server_port}/video",
                ) as (proc, source),
            ):
                wait(
                    lambda: "/at/1/720" in positions,
                    "private page scrolled before transfer",
                )
                existing = set(browser_windows())
                scale = user.GetDpiForWindow(source) / 96

                def mouse(msg, x, y):
                    user.SendMessageW(
                        source,
                        msg,
                        int(msg != 0x202),
                        (round(x * scale) & 0xFFFF)
                        | ((round(y * scale) & 0xFFFF) << 16),
                    )

                if join_sibling:
                    # Leave a second tab in the source so the detached tab can move back.
                    mouse(0x201, 70, 99)
                    mouse(0x202, 70, 99)
                    mouse(0x201, 70, 67)
                    mouse(0x202, 70, 67)
                mouse(0x201, 70, 67)
                mouse(0x200, -70, 67)
                wait(lambda: windows(proc.pid, "SiluneDraggedTab"), "private preview")
                mouse(0x202, -70, 67)
                target = wait(
                    lambda: next(iter(set(browser_windows()) - existing), None),
                    "new private window",
                )
                assert "Private" in win32gui.GetWindowText(target)
                wait(
                    lambda: "/at/2/720" in positions,
                    "moved private page loaded at its original scroll position",
                )
                assert (
                    "tab_fixture=present" not in visits[0]
                    and "tab_fixture=present" in visits[-1]
                ), visits
                wait(
                    lambda: not windows(proc.pid, "SiluneDraggedTab"),
                    "new process accepted private tab",
                )
                if join_sibling:
                    assert user.IsWindow(source)
                    peer_drag(source, target, scale, False)()
                    wait(
                        lambda: not user.IsWindow(target),
                        "last tab rejoined its private sibling",
                    )
                    wait(
                        lambda: "/at/3/720" in positions,
                        "private peer restored the reading position",
                    )
                    assert "tab_fixture=present" in visits[-1]
                    assert set(browser_windows()) == existing
                    return
            assert user.IsWindow(target) and list(
                private_temp.glob("Aeris-Private-*")
            ), "private session lost with source window"
            with application(exe, root) as (_, public_window):
                wait(
                    lambda: win32gui.FindWindowEx(public_window, 0, "Edit", None),
                    "regular window ready",
                )
                pid = win32process.GetWindowThreadProcessId(target)[1]

                def held():
                    wait(
                        lambda: any(
                            win32gui.GetWindowText(card)
                            == "Different profile or session"
                            for card in windows(pid, "SiluneDraggedTab")
                        ),
                        "incompatible destination is identified before release",
                    )

                public_drop = peer_drag(public_window, target, scale, False, held=held)
                expected = set(browser_windows())
                public_drop()
                pid = win32process.GetWindowThreadProcessId(target)[1]
                wait(
                    lambda: not windows(pid, "SiluneDraggedTab"),
                    "private tab refused public destination",
                )
                assert set(browser_windows()) == expected
                assert len(visits) == 2, visits
            user.PostMessageW(target, 0x10, 0, 0)
            wait(lambda: not user.IsWindow(target), "closed private destination")
            wait(
                lambda: not list(private_temp.glob("Aeris-Private-*")),
                "private directory released by last window",
            )
        finally:
            if target and user.IsWindow(target):
                user.PostMessageW(target, 0x10, 0, 0)
            server.shutdown()


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    exe = str(Path(sys.argv[1]).resolve())
    for layout, single, background in [
        (True, False, False),
        (False, False, True),
        (True, True, False),
    ]:
        gesture(exe, layout, single, background)
    gesture(exe, True, far_edge=True)
    gesture(exe, False, far_edge=True)
    detachment_sensitivity(exe)
    private_web_tab(exe)
    private_web_tab(exe, join_sibling=True)
    print(
        "Tab moves passed in both layouts, including new and existing windows, insertion, last-tab closure, startup session recovery, rollback, private cookies, scroll and isolation."
    )
