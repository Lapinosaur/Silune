"""Exercise native sidebar media rows on local pages with independent playback sources."""

import argparse
import ctypes
import hashlib
import io
import json
import math
import os
from pathlib import Path
import socket
import sqlite3
import struct
import tempfile
import threading
import time
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

import win32gui
from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import user, wait
from verify_windows_setup import endpoint


def tone():
    out = io.BytesIO()
    with wave.open(out, "wb") as file:
        file.setparams((1, 2, 8000, 8000, "NONE", "not compressed"))
        file.writeframes(
            b"".join(
                struct.pack("<h", round(2400 * math.sin(i * 0.24))) for i in range(8000)
            )
        )
    return out.getvalue()


def verify(exe, spaces=False, layout=None):
    audio = tone()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/tone.wav":
                body = audio
                kind = "audio/wav"
            else:
                child = ""
                if self.path == "/first":
                    child = f"<iframe src='http://localhost:{self.server.server_port}/embed' allow='autoplay'></iframe>"
                if self.path == "/embed":
                    child = "<iframe src='/nested' allow='autoplay'></iframe>"
                body = f"""<!doctype html><title>{self.path[1:]}</title>{child}
                <audio id=live src=/tone.wav loop></audio><audio id=idle src=/tone.wav loop></audio>""".encode()
                kind = "text/html"
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    class Server(ThreadingHTTPServer):
        def __exit__(self, *args):
            self.shutdown()
            super().__exit__(*args)

    with (
        Server(("127.0.0.1", 0), Handler) as server,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp,
        sync_playwright() as pw,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        base = f"http://127.0.0.1:{server.server_port}"
        folder = Path(tmp) / "AerisPrototype"
        folder.mkdir()
        with sqlite3.connect(folder / "library.sqlite") as db:
            db.executescript("""CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
              INSERT INTO desktop_settings VALUES('welcome_complete',1);
              CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);""")
            if layout == "disabled":
                db.executescript(
                    "CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO visual_preferences VALUES('sidebar.player',0);"
                )
            if spaces:
                db.executescript("""
                    CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO workspace_settings VALUES('spaces',1),('spaces.commandNumbers',1);
                    CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                    INSERT INTO spaces VALUES(1,1,'First',NULL),(2,1,'Second',NULL);
                """)
            state = dict(
                active=0,
                side_width=220,
                horizontal=layout == "horizontal",
                tabs=[
                    dict(url=f"{base}/{name}", title=name, named=True)
                    for name in ("first", "second", "third")
                ],
            )
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        args = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --autoplay-policy=no-user-gesture-required --no-proxy-server"
        with (
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args),
            application(exe, tmp) as (proc, hwnd),
        ):
            ctx = pw.chromium.connect_over_cdp(
                wait(lambda: endpoint(port), "local debugger")
            ).contexts[0]

            def page(name):
                def find():
                    ctx.cookies()
                    return next(
                        (p for p in ctx.pages if p.url == f"{base}/{name}"), None
                    )

                return wait(find, name)

            first = page("first")
            first.wait_for_load_state()
            if not spaces and layout is None:
                wait(
                    lambda: first.main_frame.child_frames
                    and first.main_frame.child_frames[0].child_frames
                    or first.wait_for_timeout(50),
                    "nested frame",
                )
                cross = first.main_frame.child_frames[0]
                leaf = cross.child_frames[0]

            def switch(n):
                chord(hwnd, ord(str(n)), lambda: time.sleep(0.13) or True)

            def check_selected_on_close(name):
                user.PostMessageW(hwnd, 0x10, 0, 0)
                proc.wait(8)
                with sqlite3.connect(folder / "library.sqlite") as connection:
                    raw = connection.execute(
                        "SELECT state FROM session WHERE id=1"
                    ).fetchone()[0]
                state = json.loads(raw)
                assert state["tabs"][state["active"]]["url"] == base + "/" + name, (
                    state["active"]
                )

            def start_audio(frame):
                frame.evaluate("live.play()")

            def audio_state(frame, paused):
                frame.wait_for_function(
                    "expected => live.paused === expected && idle.paused",
                    arg=paused,
                    timeout=6000,
                )

            def click(row, control, count=1):
                scale = user.GetDpiForWindow(hwnd) / 96
                _, _, _, height = win32gui.GetClientRect(hwnd)
                x = {"toggle": 196, "visit": 60, "dismiss": 173}[control]
                y = height / scale - 87 - (count - row - 1) * 34
                point = round(y * scale) << 16 | round(x * scale)
                user.PostMessageW(hwnd, 0x200, 0, point)
                user.PostMessageW(hwnd, 0x201, 1, point)
                user.PostMessageW(hwnd, 0x202, 0, point)

            if layout:
                start_audio(first)
                switch(2)
                page("second").wait_for_timeout(900)
                click(0, "toggle")
                first.wait_for_timeout(400)
                audio_state(first, False)
                check_selected_on_close("second")
                return {f"playback_unaffected_with_{layout}_player_layout": True}

            if spaces:

                def current_space():
                    with sqlite3.connect(folder / "library.sqlite") as connection:
                        row = connection.execute(
                            "SELECT space FROM recent_space WHERE profile=1"
                        ).fetchone()
                        return row[0] if row else None

                start_audio(first)
                first.wait_for_timeout(750)
                chord(hwnd, ord("2"), lambda: current_space() == 2)
                first.wait_for_timeout(550)
                click(0, "toggle")
                audio_state(first, True)
                first.wait_for_timeout(550)
                click(0, "visit")
                wait(lambda: current_space() == 1, "source Space restored")
                first.wait_for_function("!document.hidden && live.paused")
                start_audio(first)
                first.wait_for_timeout(450)
                chord(hwnd, ord("2"), lambda: current_space() == 2)
                first.wait_for_timeout(450)
                click(0, "toggle")
                audio_state(first, True)
                first.goto(base + "/fresh")
                first.wait_for_timeout(550)
                click(0, "visit")
                first.wait_for_timeout(400)
                assert current_space() == 2
                return {
                    "parked_space_row_pauses_and_selects_its_original_tab": True,
                    "navigation_dismisses_a_paused_row": True,
                }
            start_audio(first)
            start_audio(cross)
            start_audio(leaf)
            setup_context = """async()=>{
                window.liveContext = new AudioContext();
                window.idleContext = new AudioContext();
                await idleContext.suspend();
                const oscillator = liveContext.createOscillator();
                const gain = liveContext.createGain();
                gain.gain.value = .035;
                oscillator.connect(gain);
                gain.connect(liveContext.destination);
                oscillator.start();
                await liveContext.resume();
            }"""
            first.evaluate(setup_context)
            cross.evaluate(setup_context)
            first.evaluate("""async()=>{
                window.loose = new Audio('/tone.wav');
                window.enclosed = new Audio('/tone.wav');
                document.body.appendChild(document.createElement('div')).attachShadow({mode:'closed'}).append(enclosed);
                loose.loop = enclosed.loop = true;
                await Promise.all([enclosed.play(),loose.play()]);
            }""")
            switch(2)
            second = page("second")
            second.evaluate(setup_context)
            switch(3)
            page("third").wait_for_timeout(1100)
            click(1, "toggle", 2)
            for target in (first, cross, leaf):
                audio_state(target, True)
            assert second.evaluate("liveContext.state === 'running'")
            first.wait_for_function(
                "liveContext.state==='suspended' && idleContext.state==='suspended'",
                timeout=5000,
            )
            first.wait_for_function("loose.paused && enclosed.paused")
            cross.wait_for_function("liveContext.state === 'suspended'", timeout=5000)
            first.wait_for_timeout(450)
            click(1, "toggle", 2)
            for target in (first, cross, leaf):
                audio_state(target, False)
            first.wait_for_function(
                "liveContext.state==='running' && idleContext.state==='suspended'",
                timeout=5000,
            )
            first.wait_for_function("!loose.paused && !enclosed.paused")
            cross.wait_for_function("liveContext.state === 'running'", timeout=5000)
            # Now first is the newest of the two audible background rows.
            first.wait_for_timeout(750)
            click(1, "toggle", 2)
            second.wait_for_function("liveContext.state === 'suspended'")
            second.wait_for_timeout(650)
            click(1, "dismiss", 2)
            second.wait_for_timeout(250)
            second.wait_for_function("liveContext.state === 'suspended'")
            click(0, "visit")
            first.wait_for_timeout(250)
            check_selected_on_close("first")
            return {
                "two_background_rows_target_the_selected_tab": True,
                "pause_and_resume_top_cross_origin_and_nested_html_audio": True,
                "suspend_and_resume_running_web_audio_context": True,
                "previously_paused_elements_and_suspended_context_remain_paused": True,
                "dismiss_releases_player_without_starting_media": True,
                "visit_selects_the_source_tab": True,
                "closed_shadow_and_detached_media_resume": True,
                "pure_web_audio_tab_pauses_and_remains_suspended_after_dismiss": True,
                "cross_site_web_audio_suspended": True,
            }


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe", type=Path)
    args = parser.parse_args()
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    print(
        json.dumps(
            {
                "executable_sha256": hashlib.sha256(args.exe.read_bytes()).hexdigest(),
                "checks": {
                    **verify(str(args.exe.resolve())),
                    **verify(str(args.exe.resolve()), spaces=True),
                    **verify(str(args.exe.resolve()), layout="disabled"),
                    **verify(str(args.exe.resolve()), layout="horizontal"),
                },
            },
            indent=2,
        )
    )
