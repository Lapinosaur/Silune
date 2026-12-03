"""Exercise Peek in the real Windows page host with a disposable profile."""

import ctypes
from ctypes import wintypes
import io
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import threading
import time
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_windows_setup import endpoint


def exercise(executable, origin, requests, follows):
    checks = {}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        data = Path(root) / "AerisPrototype"
        data.mkdir()
        dbpath = data / "library.sqlite"
        with sqlite3.connect(dbpath) as db:
            db.execute(
                "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
            )
            session = {
                "tabs": [
                    {"url": origin + "/owner", "group": "Research"},
                    {"url": origin + "/other"},
                ],
                "active": 0,
                "peek_link": True,
                "peek_stays": follows,
            }
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(session)])
            if not follows:
                db.execute(
                    "CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL)"
                )
                db.execute("INSERT INTO visual_preferences VALUES('motion.instant',1)")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        flags = (
            f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 "
            "--use-fake-device-for-media-stream --use-fake-ui-for-media-stream"
        )
        with (
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
            application(executable, root) as (proc, hwnd),
            sync_playwright() as play,
        ):
            context = play.chromium.connect_over_cdp(
                wait(lambda: endpoint(port), "debugger")
            ).contexts[0]

            def page(path):
                if context.pages:
                    context.pages[0].wait_for_timeout(20)
                return next((p for p in context.pages if p.url == origin + path), None)

            def child(name):
                return next(iter(windows(proc.pid, name, hwnd)), None)

            owner = wait(lambda: page("/owner"), "owner document")
            owner.wait_for_function("window[Symbol.for('aeris.pageInput')]?.peek")

            def open_preview():
                owner.locator("a").click(modifiers=["Shift"])
                overlay = wait(lambda: child("AerisLinkPeek"), "visible Peek")
                return overlay, wait(lambda: page("/preview"), "preview document")

            samples = []
            done = threading.Event()

            def sample_backdrop():
                while not done.is_set():
                    backdrop = child("SilunePeekBackdrop")
                    alpha = ctypes.c_ubyte()
                    rect = wintypes.RECT()
                    if (
                        backdrop
                        and user.GetLayeredWindowAttributes(
                            backdrop, None, ctypes.byref(alpha), None
                        )
                        and user.GetWindowRect(backdrop, ctypes.byref(rect))
                    ):
                        overlay = child("AerisLinkPeek")
                        panel = wintypes.RECT()
                        panel_width = (
                            panel.right - panel.left
                            if overlay
                            and user.GetWindowRect(overlay, ctypes.byref(panel))
                            else 0
                        )
                        samples.append(
                            (
                                time.perf_counter(),
                                alpha.value,
                                (rect.left, rect.top, rect.right, rect.bottom),
                                panel_width,
                            )
                        )
                        # The panel settles after the backdrop reaches full opacity.
                        if alpha.value == 56 and time.perf_counter() - samples[0][0] >= 0.32:
                            break
                    done.wait(0.004)

            sampler = threading.Thread(target=sample_backdrop)
            sampler.start()
            try:
                overlay, preview = open_preview()
                sampler.join(3)
            finally:
                done.set()
                sampler.join()
            assert samples and samples[-1][1] == 56, samples
            assert len({entry[2] for entry in samples}) == 1
            levels = sorted({entry[1] for entry in samples})
            if not follows:
                assert levels == [56], levels
                chord(hwnd, ord("2"), lambda: not child("AerisLinkPeek"))
                wait(
                    lambda: preview.is_closed() or not page("/preview"),
                    "preview destroyed",
                )
                chord(hwnd, ord("1"), lambda: not owner.evaluate("document.hidden"))
                assert not child("AerisLinkPeek")
                return {
                    "changing_tabs_dismisses_peek_when_disabled": True,
                    "reduced_motion_backdrop_alpha": levels,
                }

            assert len(levels) >= 3 and levels[0] < 56, levels
            widths = sorted({entry[3] for entry in samples if entry[3] > 10})
            assert len(widths) >= 2 and widths[-1] - widths[0] >= 2, widths
            checks["panel_scale_width_pixels"] = widths
            tools = []
            for command in (2, 1, 3):
                rect = wintypes.RECT()
                assert user.GetWindowRect(
                    user.GetDlgItem(overlay, command), ctypes.byref(rect)
                )
                tools.append((rect.left, rect.top, rect.right, rect.bottom))
            assert len({r[0] for r in tools}) == 1 and all(
                r[2] - r[0] == r[3] - r[1] for r in tools
            )
            assert tools[0][3] < tools[1][1] < tools[1][3] < tools[2][1]
            assert user.WindowFromPoint(
                wintypes.POINT(tools[0][0] + 4, tools[2][3] + 10)
            ) == child("SilunePeekBackdrop")
            checks["three_compact_gutter_buttons_and_click_through_margin"] = True
            checks["backdrop_reveal"] = {
                "alpha_levels": levels,
                "duration_ms_from_first_visible_sample": round(
                    (samples[-1][0] - samples[0][0]) * 1000
                ),
                "bounds_remained_fixed": True,
            }

            preview.get_by_role("button", name="Play").click()
            preview.wait_for_function("!document.querySelector('#playing').paused")
            inner = preview.frame(name="inner")
            assert inner is not None
            nested = wait(
                lambda: next(
                    (f for f in inner.child_frames if f.name == "nested"), None
                ),
                "nested preview frame",
            )
            assert inner.url.split("/")[2] != origin.split("/")[2]
            inner.get_by_text("Play frame").click()
            nested.get_by_text("Play nested").click()
            for frame in (inner, nested):
                frame.wait_for_function("!document.querySelector('audio').paused")
            track_state = """() => window.capture.getTracks().sort((a,b)=>a.kind.localeCompare(b.kind)).map(t=>[t.kind,t.enabled,t.readyState])"""
            preview.evaluate(
                """async () => { window.capture = await navigator.mediaDevices.getUserMedia({audio:true, video:true}); }"""
            )
            assert preview.evaluate(track_state) == [
                ["audio", True, "live"],
                ["video", True, "live"],
            ]
            preview.evaluate("window.keepThisDocument = 42")
            chord(hwnd, ord("2"), lambda: not child("AerisLinkPeek"))
            wait(
                lambda: preview.locator("#playing").evaluate("media => media.paused"),
                "hidden preview playback paused",
            )
            for frame in (inner, nested):
                wait(
                    lambda: frame.evaluate("document.querySelector('audio').paused"),
                    "background frame paused",
                )
            wait(
                lambda: preview.evaluate(track_state)
                == [["audio", False, "live"], ["video", False, "live"]],
                "microphone and camera disabled",
            )
            assert preview.evaluate(
                """async () => { try { await navigator.mediaDevices.getUserMedia({audio:true}); return false; } catch(e) { return e.name === 'NotAllowedError'; } }"""
            )
            user.PostMessageW(hwnd, 0x100, 0x1B, 1)
            chord(hwnd, ord("1"), lambda: child("AerisLinkPeek"))
            preview.wait_for_function(
                "!document.hidden && !document.querySelector('#playing').paused"
            )
            assert preview.locator("#idle").evaluate("el => el.paused")
            assert preview.evaluate("window.keepThisDocument") == 42
            checks["hidden_peek_pauses_and_resumes_only_previously_playing_media"] = (
                True
            )
            for frame in (inner, nested):
                frame.wait_for_function(
                    "!document.querySelector('audio').paused && document.querySelector('#idle').paused"
                )
            wait(
                lambda: preview.evaluate(track_state)
                == [["audio", True, "live"], ["video", True, "live"]],
                "same microphone and camera resumed",
            )
            preview.evaluate("window.capture.getTracks().forEach(t => t.stop())")
            checks[
                "cross_origin_and_nested_media_pause_resume_without_starting_idle_audio"
            ] = True
            checks["existing_fake_camera_and_microphone_are_disabled_and_restored"] = (
                True
            )
            checks["hidden_preview_acquisition_denied_before_device_prompt"] = True
            checks["escape_on_other_tab_preserves_hidden_preview"] = True

            backdrop = child("SilunePeekBackdrop")
            rect = wintypes.RECT()
            assert user.GetWindowRect(backdrop, ctypes.byref(rect))
            point = wintypes.POINT(rect.left + 3, rect.top + 3)
            # Check native hit testing before delivering a click at the exposed margin.
            assert user.WindowFromPoint(point) == backdrop
            user.SendMessageW(backdrop, 0x201, 1, 3 << 16 | 3)
            user.SendMessageW(backdrop, 0x202, 0, 3 << 16 | 3)
            wait(lambda: not child("AerisLinkPeek"), "outside click dismisses Peek")
            wait(
                lambda: preview.is_closed() or not page("/preview"),
                "old preview destroyed",
            )
            checks["outside_click_on_page_margin_dismisses_preview"] = True

            overlay, preview = open_preview()
            preview.evaluate("window.keepThisDocument = 73")
            loaded = requests.count("/preview")
            button = user.GetDlgItem(overlay, 3)
            assert user.IsWindowVisible(button)
            user.SendMessageW(button, 0xF5, 0, 0)
            wait(lambda: not child("AerisLinkPeek"), "open beside")
            preview.wait_for_function(
                "!document.hidden && window.keepThisDocument === 73"
            )
            assert not owner.evaluate("document.hidden")
            assert requests.count("/preview") == loaded
            checks["open_beside_preserves_live_document_and_owner"] = True
        with sqlite3.connect(dbpath) as db:
            state = json.loads(
                db.execute("SELECT state FROM session WHERE id=1").fetchone()[0]
            )
            tabs = state["tabs"]
            left, right = [tabs[i] for i in state["split"]]
            assert [left["url"], right["url"]] == [
                origin + "/owner",
                origin + "/preview",
            ]
            assert left["group"] == right["group"] == "Research"
        checks["promoted_preview_joins_owner_group_and_split"] = True
    return checks


def run(executable):
    stream = io.BytesIO()
    with wave.open(stream, "wb") as audio:
        audio.setparams((1, 2, 8000, 0, "NONE", "uncompressed"))
        audio.writeframes(bytes(16000))
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            body = b"<title>Owner</title><a href=/preview>Preview</a>"
            mime = "text/html"
            if self.path == "/preview":
                body = b"""<title>Preview</title><audio id=playing loop src=/sound.wav></audio>
                <audio id=idle src=/sound.wav></audio><button onclick="playing.play()">Play</button>"""
                body += f'<iframe name=inner allow="autoplay" src="{child_origin}/frame"></iframe>'.encode()
            elif self.path in ("/frame", "/nested"):
                label = "Play frame" if self.path == "/frame" else "Play nested"
                body = (
                    f"<audio id=playing loop src=/sound.wav></audio><audio id=idle src=/sound.wav></audio>"
                    f'<button onclick="playing.play()">{label}</button>'
                ).encode()
                if self.path == "/frame":
                    body += f'<iframe name=nested allow="autoplay" src="{origin}/nested"></iframe>'.encode()
            elif self.path == "/sound.wav":
                body, mime = stream.getvalue(), "audio/wav"
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    with (
        ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server,
        ThreadingHTTPServer(("127.0.0.1", 0), Handler) as child_server,
    ):
        for item in (server, child_server):
            threading.Thread(target=item.serve_forever, daemon=True).start()
        child_origin = f"http://127.0.0.1:{child_server.server_port}"
        origin = f"http://127.0.0.1:{server.server_port}"
        try:
            return {
                **exercise(executable, origin, requests, True),
                **exercise(executable, origin, requests, False),
            }
        finally:
            server.shutdown()
            child_server.shutdown()


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
