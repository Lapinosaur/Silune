"""Measure the native loading line and rotating status mark using Windows Graphics Capture."""

import ctypes
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
import time

import numpy as np
from windows_capture import WindowsCapture
from verify_browser_controls import application
from verify_link_preview import user, wait


def verify_layout(exe, horizontal):
    advance, requested, headers, resource, finish = [
        threading.Event() for _ in range(5)
    ]

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/start":
                body = b"<title>Progress</title><script>fetch('/advance').then(()=>location.replace('/slow'))</script>"
            elif self.path == "/advance":
                advance.wait(35)
                body = b"go"
            elif self.path == "/slow":
                requested.set()
                headers.wait(35)
                body = b"<title>Progress</title><img src='/image'>"
            elif self.path == "/image":
                resource.set()
                finish.wait(35)
                body = b""
            else:
                body = b""
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    frames = []
    lock = threading.Lock()
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
            root = Path(tmp) / "AerisPrototype"
            root.mkdir()
            url = f"http://127.0.0.1:{server.server_port}/start"
            with sqlite3.connect(root / "library.sqlite") as db:
                db.execute(
                    "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
                )
                db.execute(
                    "INSERT INTO session VALUES(1,?)",
                    [
                        json.dumps(
                            {
                                "tabs": [
                                    {"url": url, "title": "Progress", "named": True}
                                ],
                                "active": 0,
                                "horizontal": horizontal,
                                "dark": False,
                                "material": 2,
                                "side_width": 240,
                            }
                        )
                    ],
                )
            db.close()
            with application(exe, tmp) as (_, hwnd):
                scale = user.GetDpiForWindow(hwnd) / 96
                user.PostMessageW(hwnd, 0x200, 0, (380 << 16) | 600)
                capture = WindowsCapture(
                    cursor_capture=False, draw_border=False, window_hwnd=hwnd
                )

                @capture.event
                def on_frame_arrived(frame, _control):
                    # Only retain chrome; the fixture's page never enters the measurements.
                    region = frame.frame_buffer[
                        : round(180 * scale), : round(750 * scale), :3
                    ].copy()
                    with lock:
                        frames.append((time.monotonic(), region))
                        del frames[:-80]

                @capture.event
                def on_closed():
                    pass

                control = capture.start_free_threaded()
                try:
                    wait(lambda: len(frames) > 0, "native window frame")
                    time.sleep(0.8)
                    with lock:
                        baseline = frames[-1][1].copy()
                    advance.set()
                    assert requested.wait(10), "new navigation did not start"

                    def line(image):
                        b, g, r = image.transpose(2, 0, 1).astype(int)
                        blue = (b - r > 85) & (g - r > 28) & (b - g > 45)
                        blue = blue & (
                            np.abs(image.astype(int) - baseline).max(axis=2) > 25
                        )
                        y, x = np.nonzero(blue)
                        if not len(x):
                            return None
                        row = np.bincount(y).argmax()
                        run = np.flatnonzero(blue[row])
                        if len(run) < 5:
                            return None
                        return int(run[0]), int(row), int(run[-1] - run[0] + 1)

                    def latest_line():
                        with lock:
                            current = frames[-1][1]
                        return line(current)

                    start = wait(latest_line, "visible start of navigation")
                    headers.set()
                    assert resource.wait(10), (
                        "document did not request its held resource"
                    )

                    def advanced():
                        mark = latest_line()
                        return mark if mark and mark[2] > start[2] * 6 else None

                    middle = wait(advanced, "visible content progress")
                    time.sleep(0.35)
                    middle = latest_line()
                    assert middle and abs(start[0] - middle[0]) <= 2
                    # At the content milestone the line covers 65% of the tab. The ring
                    # is centred one status slot above the right end of that line.
                    full_width = middle[2] / 0.65
                    cx = round(
                        middle[0] + full_width - (5 if horizontal else 6) * scale
                    )
                    cy = round(middle[1] - (12 if horizontal else 11) * scale)
                    radius = round(7 * scale)
                    sample_since = time.monotonic()
                    time.sleep(0.35)
                    with lock:
                        clips = [
                            im[
                                max(cy - radius, 0) : cy + radius + 1,
                                max(cx - radius, 0) : cx + radius + 1,
                            ]
                            for stamp, im in frames
                            if stamp >= sample_since
                        ]
                    assert len(clips) >= 3, (
                        "compositor did not deliver rotating ring frames"
                    )
                    changes = max(
                        np.count_nonzero(
                            np.abs(a.astype(int) - clips[0]).max(axis=2) > 8
                        )
                        for a in clips[1:]
                    )
                    assert changes >= 3, (
                        "ring did not rotate",
                        start,
                        middle,
                        cx,
                        cy,
                        changes,
                    )
                    end_since = time.monotonic()
                    finish.set()
                    wait(lambda: latest_line() is None, "completed line disappeared")
                    with lock:
                        completed = [
                            line(im) for stamp, im in frames if stamp >= end_since
                        ]
                    longest = max(mark[2] for mark in completed if mark)
                    assert longest > middle[2] * 1.42, (middle, longest)
                    with lock:
                        final = frames[-1][1][
                            cy - radius : cy + radius + 1, cx - radius : cx + radius + 1
                        ]
                    initial = baseline[
                        cy - radius : cy + radius + 1, cx - radius : cx + radius + 1
                    ]
                    assert np.max(np.abs(final.astype(int) - initial)) < 9, (
                        "loading ring remained after completion"
                    )
                    return {
                        "initial_pixels": start[2],
                        "content_pixels": middle[2],
                        "completion_pixels": longest,
                        "changed_ring_pixels": int(changes),
                        "line_and_ring_cleared": True,
                    }
                finally:
                    for event in (advance, headers, finish):
                        event.set()
                    control.stop()
                    control.wait()
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    exe = str(Path(sys.argv[1]).resolve())
    print(
        json.dumps(
            {
                layout: verify_layout(exe, layout == "horizontal")
                for layout in ("vertical", "horizontal")
            },
            indent=2,
        )
    )
