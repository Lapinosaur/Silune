"""Measure the selected tab's visible travel using only its Windows chrome pixels."""

import json
from pathlib import Path
import sqlite3
import sys
from tempfile import TemporaryDirectory
from threading import Event, Lock, Thread
from time import perf_counter, sleep
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy as np
import win32api
from windows_capture import WindowsCapture
from verify_browser_controls import application, chord
from verify_link_preview import user


def measure(exe, url, reduced):
    with TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        directory = Path(tmp) / "AerisPrototype"
        directory.mkdir()
        with sqlite3.connect(directory / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            """)
            db.execute(
                "INSERT INTO visual_preferences VALUES('motion.instant', ?)",
                (int(reduced),),
            )
            state = {
                "active": 0,
                "liquid_tabs": True,
                "material": 2,
                "dark": False,
                "side_width": 240,
                "tabs": [
                    {"url": url + name, "title": name, "named": True} for name in "ABCD"
                ],
            }
            db.execute("INSERT INTO session VALUES(1,?)", (json.dumps(state),))
        with application(exe, tmp) as (_, hwnd):
            scale = user.GetDpiForWindow(hwnd) / 96
            monitor = win32api.MonitorFromWindow(hwnd, 2)
            device = win32api.GetMonitorInfo(monitor)["Device"]
            refresh_hz = win32api.EnumDisplaySettings(device, -1).DisplayFrequency
            frames = []
            lock = Lock()
            fresh = Event()
            capture = WindowsCapture(
                cursor_capture=False,
                draw_border=False,
                minimum_update_interval=1,
                window_hwnd=hwnd,
            )

            @capture.event
            def on_frame_arrived(frame, _control):
                timestamp = perf_counter()
                # A title-free stripe inside four tab rows, entirely inside our fixture window.
                stripe = frame.frame_buffer[
                    round(45 * scale) : round(255 * scale),
                    round(150 * scale) : round(166 * scale),
                    :3,
                ]
                profile = stripe.mean(axis=(1, 2))
                with lock:
                    frames.append((timestamp, profile))
                fresh.set()

            @capture.event
            def on_closed():
                pass

            def latest():
                with lock:
                    return frames[-1][1].copy()

            def select(number):
                chord(hwnd, ord(str(number)), lambda: sleep(0.10) or True)

            def pulse():
                user.InvalidateRect(hwnd, None, False)

            def sample(number):
                with lock:
                    first = len(frames)
                start = perf_counter()
                select(number)
                sleep(0.72)
                pulse()
                sleep(0.10)
                with lock:
                    return start, frames[first:].copy()

            control = capture.start_free_threaded()
            try:
                assert fresh.wait(8), "No capture of the fixture window"
                sleep(1.0)
                select(4)
                sleep(0.85)
                pulse()
                sleep(0.1)
                last = latest()
                select(1)
                sleep(0.85)
                pulse()
                sleep(0.1)
                first = latest()
                # Estimate the unselected colour independently at every pixel.
                ground = np.maximum(first, last)
                first_signal = ground - first
                last_signal = ground - last

                def centre(signal):
                    hits = np.flatnonzero(signal > 7)
                    assert len(hits) >= 12 * scale, "Selection did not cover a tab row"
                    return float(np.median(hits))

                a, b = centre(first_signal), centre(last_signal)
                assert 78 < (b - a) / scale < 125, (a, b, scale)
                margin = round(21 * scale)
                low, high = max(0, int(a) - margin), min(len(ground), int(b) + margin)

                def position(profile):
                    value = np.maximum(ground[low:high] - profile[low:high] - 4, 0)
                    if value.sum() < 20:
                        return None
                    return low + float(np.average(np.arange(len(value)), weights=value))

                runs = []
                for n in [4, 1, 4]:
                    start, observed = sample(n)
                    start_y, end_y = (a, b) if n == 4 else (b, a)
                    span = end_y - start_y
                    path = [
                        (t - start, (y - start_y) / span)
                        for t, profile in observed
                        if (y := position(profile)) is not None
                    ]
                    assert path and abs(1 - path[-1][1]) < 0.028, path
                    moving = [(t, f) for t, f in path if 0.035 < f < 0.965]
                    if reduced:
                        assert not moving, moving
                    else:
                        assert len({round(f, 2) for _, f in moving}) >= 3, path
                    last_off = max(
                        (i for i, (_, f) in enumerate(path) if abs(f - 1) > 0.028),
                        default=-1,
                    )
                    arrived = path[last_off + 1][0]
                    changes = []
                    for t, fraction in moving:
                        bucket = round(fraction, 2)
                        if not changes or bucket != changes[-1][1]:
                            changes.append((t, bucket))
                    deltas = np.diff([t for t, _ in changes]) * 1000
                    all_intervals = (
                        np.diff([t for t, _ in observed if t - start < 0.45]) * 1000
                    )
                    runs.append(
                        {
                            "distance_dip": round(abs(span) / scale, 2),
                            "median_capture_interval_first_450ms": round(
                                float(np.median(all_intervals)), 1
                            )
                            if len(all_intervals)
                            else None,
                            "intermediate_positions": len(
                                {round(f, 2) for _, f in moving}
                            ),
                            "arrival_ms_within_2_8_percent": round(arrived * 1000, 1),
                            "median_interval_between_intermediate_frames_ms": round(
                                float(np.median(deltas)), 1
                            )
                            if len(deltas)
                            else None,
                            "largest_observed_overshoot_percent": round(
                                max(0.0, max(f for _, f in path) - 1) * 100, 1
                            ),
                        }
                    )
                return {"monitor_reported_hz": refresh_hz, "runs": runs}
            finally:
                control.stop()
                control.wait()


def verify(executable):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"<title>Tab</title>")

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        worker = Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            origin = f"http://127.0.0.1:{server.server_port}/"
            return {
                "animated": measure(executable, origin, False),
                "reduced_motion": measure(executable, origin, True),
            }
        finally:
            server.shutdown()


if __name__ == "__main__":
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
