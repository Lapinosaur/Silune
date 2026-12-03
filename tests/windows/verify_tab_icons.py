"""Capture only the fixture window to check restored tab icons before the page loads."""

import ctypes
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sqlite3
import struct
import sys
import tempfile
import threading
import time
import zlib

import numpy as np
from windows_capture import WindowsCapture
from verify_browser_controls import application
from verify_link_preview import user, wait


def favicon():
    def chunk(kind, data):
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data))
        )

    pixels = (b"\0" + bytes((245, 12, 195)) * 32) * 32
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">2I5B", 32, 32, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(pixels))
        + chunk(b"IEND", b"")
    )


def captured(hwnd, horizontal, accept):
    scale = user.GetDpiForWindow(hwnd) / 96
    samples = []
    captured_frame = threading.Event()
    capture = WindowsCapture(cursor_capture=False, draw_border=False, window_hwnd=hwnd)

    @capture.event
    def on_frame_arrived(frame, _control):
        height, width = (54, 1000) if horizontal else (260, 190)
        # Only the top strip or column of our temporary browser is measured.
        crop = frame.frame_buffer[: round(height * scale), : round(width * scale), :3]
        if accept(crop):
            samples[:] = [crop.copy()]
            captured_frame.set()

    @capture.event
    def on_closed():
        pass

    control = capture.start_free_threaded()
    try:
        for _ in range(20):
            if captured_frame.wait(0.25):
                return samples[0]
            user.InvalidateRect(hwnd, None, False)
        raise AssertionError(
            "The expected tab icon did not appear in the fixture window"
        )
    finally:
        control.stop()
        control.wait()


def pink(image):
    blue, green, red = image.transpose(2, 0, 1)
    return (red > 185) & (green < 72) & (blue > 140)


def run(exe):
    requests = []

    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.path == "/brand.png":
                content, body = "image/png", favicon()
            elif self.path.startswith("/docs/"):
                content, body = (
                    "text/html",
                    b"<title>Documentation</title><link rel=icon href=/brand.png>",
                )
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", content)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Page)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            folder = Path(root) / "AerisPrototype"
            folder.mkdir()
            url = f"http://127.0.0.1:{server.server_port}/docs/guide"
            with sqlite3.connect(folder / "library.sqlite", timeout=10) as db:
                db.execute(
                    "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
                )

                def session(urls, horizontal=False, letters=False):
                    state = dict(
                        active=0,
                        dark=False,
                        horizontal=horizontal,
                        tab_letters=letters,
                        tabs=[dict(url=u, title="Fixture", named=True) for u in urls],
                    )
                    db.execute(
                        "INSERT OR REPLACE INTO session VALUES(1,?)",
                        [json.dumps(state)],
                    )
                    db.commit()

                def stored():
                    try:
                        return db.execute(
                            "SELECT length(icon) FROM tab_icons WHERE store=1 AND path='/docs/guide'"
                        ).fetchone()
                    except sqlite3.OperationalError:
                        return None

                session([url + "?first=1"])
                with application(exe, root):
                    assert wait(stored, "WebView2 delivered its PNG favicon")[0] > 0
                assert "/brand.png" in requests
                observations = {}
                for horizontal in (False, True):
                    key = "horizontal" if horizontal else "vertical"

                    def measure(link, letters, predicate):
                        session(["aeris://scroll", link], horizontal, letters)
                        with application(exe, root) as (_, hwnd):
                            time.sleep(0.8)
                            return captured(hwnd, horizontal, predicate)

                    saved = measure(
                        url + "?restored=1", False, lambda crop: pink(crop).sum() >= 35
                    )
                    ys, xs = np.nonzero(pink(saved))
                    bounds = np.s_[ys.min() : ys.max() + 1, xs.min() : xs.max() + 1]

                    def mark(crop):
                        tile = crop[bounds]
                        return (
                            tile.size
                            and not pink(tile).any()
                            and int(tile.max()) - int(tile.min()) > 35
                        )

                    letters = measure(url + "?restored=1", True, mark)[bounds]
                    missing = measure(
                        "http://127.0.0.2/docs/never-requested",
                        False,
                        lambda crop: mark(crop)
                        and np.abs(crop[bounds].astype(int) - letters).mean() < 5,
                    )[bounds]
                    observations[key] = dict(
                        cached_brand_pixels=int(pink(saved).sum()),
                        letter_contrast=int(letters.max()) - int(letters.min()),
                        missing_icon_matches_letter=bool(
                            np.abs(letters.astype(int) - missing).mean() < 5
                        ),
                    )
                assert not any("restored" in path for path in requests), requests
                observations["restored_tab_loaded_no_document"] = True
                return observations
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
