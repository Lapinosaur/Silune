"""Exercise automatic floating video across browser workspaces and native displays."""

import ctypes
import hashlib
import json
import os
import socket
import sqlite3
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest.mock import patch
from urllib.request import urlopen

import win32api
import win32gui
from playwright.sync_api import sync_playwright

from verify_browser_controls import application, chord
from verify_document_pip import foreground
from verify_link_preview import user, wait, windows


def verify(exe, display_focus, mode=1, system=False):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    monitors = [rect for _, _, rect in win32api.EnumDisplayMonitors()]
    checks = {}

    class Server(ThreadingHTTPServer):
        def __exit__(self, *args):
            self.shutdown()
            super().__exit__(*args)

    class Fixture(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"<title>Floating media fixture</title><body></body>")

        def log_message(self, *_):
            pass

    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp,
        Server(("127.0.0.1", 0), Fixture) as server,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}/video"
        data = Path(tmp) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                INSERT INTO browser_options VALUES('auto_float',1);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('float.style',0),('float.flicks',1);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces',1),('spaces.commandNumbers',1);
                CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                INSERT INTO spaces VALUES(1,1,'First',NULL),(2,1,'Second',NULL);
            """)
            db.execute(
                "UPDATE browser_options SET value=? WHERE name='auto_float'", (mode,)
            )
            db.execute(
                "UPDATE visual_preferences SET value=? WHERE key='float.style'",
                (int(system),),
            )
            db.commit()
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]

            def endpoint():
                try:
                    return json.load(
                        urlopen(f"http://127.0.0.1:{port}/json/version", timeout=0.5)
                    )["webSocketDebuggerUrl"]
                except OSError:
                    return None

            args = f"--remote-debugging-address=127.0.0.1 --remote-debugging-port={port} --proxy-server=127.0.0.1:1"
            with (
                patch.dict(os.environ, {"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS": args}),
                application(exe, tmp, "--open-full", url) as (proc, hwnd),
                sync_playwright() as play,
            ):
                browser = play.chromium.connect_over_cdp(wait(endpoint, "debugger"))
                context = browser.contexts[0]
                page = context.pages[0]
                page.wait_for_url(url)
                page.evaluate("""async () => {
                    const c = document.createElement('canvas');
                    const g = c.getContext('2d');
                    c.width=160; c.height=90;
                    const video=document.createElement('video');
                    video.muted=true; video.srcObject=c.captureStream(15);
                    document.body.appendChild(video);
                    setInterval(()=>g.fillRect(0,0,160,90),65);
                    await video.play(); window.testVideo=video;
                }""")

                def player():
                    return next(iter(windows(proc.pid, "AerisFloatingVideo")), None)

                def space():
                    row = db.execute(
                        "SELECT space FROM recent_space WHERE profile=1"
                    ).fetchone()
                    return row and row[0]

                def switch(n):
                    chord(hwnd, ord(str(n)), lambda: space() == n)

                def mark(key):
                    checks[key] = True
                    print(key, flush=True)

                switch(2)
                if not mode:
                    time.sleep(1)
                    assert not player() and page.evaluate(
                        "!document.pictureInPictureElement"
                    )
                    mark("never_mode_leaves_video_inline")
                    return checks
                if system:
                    wait(
                        lambda: page.evaluate(
                            "document.pictureInPictureElement === testVideo"
                        ),
                        "system picture-in-picture after Space switch",
                    )
                    mark("system_player_on_space_departure")
                    switch(1)
                    wait(
                        lambda: page.evaluate(
                            "!document.pictureInPictureElement && !testVideo.paused"
                        ),
                        "system picture returned to Space",
                    )
                    mark("system_player_returns_to_source_space")
                    return checks
                if mode == 2:
                    wait(player, "tab-only preference floats the departing workspace")
                    switch(1)
                    wait(lambda: not player(), "tab-only preference restores source")
                    mark("switching_tabs_mode_restores_source")
                    return checks
                win = wait(player, "floating video from parked Space")
                wait(
                    lambda: page.evaluate(
                        "testVideo.hasAttribute('data-aeris-floating-video') && !testVideo.paused"
                    ),
                    "live reparented video",
                )
                mark("space_departure_keeps_live_video")
                controls = page.get_by_role("group", name="Video controls")
                assert controls.get_by_role("slider", name="Seek").is_disabled()
                assert controls.get_by_text("Live", exact=True).is_visible()
                assert controls.locator("[data-pip-thumbnail]").get_attribute("src") is None
                mark("live_stream_controls_do_not_load_preview_video")
                work_area = win32api.GetMonitorInfo(win32api.MonitorFromWindow(win, 2))[
                    "Work"
                ]
                margin = round(12 * user.GetDpiForWindow(win) / 96)
                for dx, dy, right, bottom in [
                    (-90, -90, False, False),
                    (90, 0, True, False),
                    (0, 90, True, True),
                ]:
                    page.mouse.move(100, 70)
                    page.mouse.wheel(dx, dy)

                    def at_corner():
                        left, top, end, foot = win32gui.GetWindowRect(win)
                        x = work_area[2] - end if right else left - work_area[0]
                        y = work_area[3] - foot if bottom else top - work_area[1]
                        return abs(x - margin) <= 1 and abs(y - margin) <= 1

                    wait(at_corner, f"native corner after trusted wheel ({dx}, {dy})")
                    time.sleep(0.42)
                mark("diagonal_and_axis_wheel_flicks")
                user.SendMessageW(win, 0x111, 4, 0)
                wait(
                    lambda: space() == 1 and not player(),
                    "return button restored source workspace",
                )
                wait(
                    lambda: page.evaluate(
                        "!testVideo.hasAttribute('data-aeris-floating-video') && !testVideo.paused"
                    ),
                    "original video restored",
                )
                mark("return_button_restores_source_space")
                switch(2)
                wait(player, "float again")
                switch(1)
                wait(lambda: not player(), "returning to workspace reclaims player")
                mark("source_space_reclaims_video")
                page.evaluate("testVideo.pause()")
                switch(2)
                time.sleep(0.6)
                assert not player()
                mark("paused_video_stays_inline")
                switch(1)
                page.evaluate("testVideo.play()")
                if display_focus and len(monitors) >= 2:
                    a, b = monitors[:2]
                    user.SetWindowPos(hwnd, 0, a[0] + 20, a[1] + 20, 720, 520, 0x10)
                    helper = win32gui.CreateWindow(
                        "STATIC",
                        "Video visibility fixture",
                        0x90000000,
                        b[0] + 30,
                        b[1] + 30,
                        300,
                        220,
                        0,
                        0,
                        0,
                        None,
                    )
                    try:
                        wait(
                            lambda: foreground(hwnd),
                            "browser active before switching displays",
                        )
                        wait(lambda: foreground(helper), "second display foreground")
                        time.sleep(1)
                        assert not player()
                        mark("second_display_leaves_visible_video_inline")
                        user.SetWindowPos(helper, 0, a[0] + 800, a[1] + 40, 320, 240, 0)
                        time.sleep(0.7)
                        assert not player()
                        mark("side_by_side_leaves_video_inline")
                        user.SetWindowPos(
                            helper, 0, a[0], a[1], a[2] - a[0], a[3] - a[1], 0
                        )
                        wait(player, "occluding the browser after leaving it")
                        mark("late_occlusion_starts_player")
                        wait(lambda: foreground(hwnd), "refocus source")
                        wait(lambda: not player(), "refocus returns video")
                        mark("refocus_returns_video")
                    finally:
                        win32gui.DestroyWindow(helper)
    return checks


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    cases = (
        [(0, False), (2, False), (1, True)]
        if "--modes" in sys.argv[3:]
        else [(1, False)]
    )
    checks = {}
    for mode, system in cases:
        checks.update(verify(exe, "--display-focus" in sys.argv[3:], mode, system))
    result = {
        "executable_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
        "display_bounds": [rect for _, _, rect in win32api.EnumDisplayMonitors()],
        "checks": checks,
    }
    Path(sys.argv[2]).write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
