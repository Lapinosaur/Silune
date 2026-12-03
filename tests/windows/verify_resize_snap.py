"""Check the resize message path against widths reported by a real WebView2 document."""

import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import math
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
from urllib.parse import parse_qs, urlsplit

import win32gui

from verify_browser_controls import application
from verify_link_preview import user, wait
from verify_tab_rows import prepare


def propose(hwnd, size, edge):
    rect = wintypes.RECT(23, 40, 23 + size, 740)
    user.SendMessageW(hwnd, 0x0214, edge, ctypes.byref(rect))  # WM_SIZING
    assert (rect.top, rect.bottom) == (40, 740)
    assert rect.right == 23 + size if edge in (1, 4, 7) else rect.left == 23
    return rect.right - rect.left


def alt_bypass(hwnd, near):
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    owner = user.GetWindowThreadProcessId(hwnd, None)
    assert user.AttachThreadInput(caller, owner, True)
    before = (ctypes.c_ubyte * 256)()
    assert user.GetKeyboardState(before)
    try:
        held = (ctypes.c_ubyte * 256).from_buffer_copy(before)
        held[0x12] = held[0xA4] = 0x80
        assert user.SetKeyboardState(held)
        assert propose(hwnd, near, 2) == near
    finally:
        user.SetKeyboardState(before)
        user.AttachThreadInput(caller, owner, False)


def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    samples = {}

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            url = urlsplit(self.path)
            body = b"""<!doctype html><title>Viewport width</title><script>
            function report() {
                const data = new URLSearchParams({page: location.pathname, width: innerWidth,
                    dpr: devicePixelRatio, tablet: matchMedia('(min-width: 768px)').matches});
                fetch('/sample?' + data);
            }
            addEventListener('resize', report); addEventListener('load', report);
            </script>"""
            if url.path == "/sample":
                fields = parse_qs(url.query)
                samples[fields["page"][0]] = (
                    int(fields["width"][0]),
                    float(fields["dpr"][0]),
                    fields["tablet"][0] == "true",
                )
                body = b""
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_):
            pass

    results = {}
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for layout, zoom in [
                ("header", 100),
                ("sidebar", 125),
                ("split", 100),
                ("fractional", 65),
            ]:
                with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
                    samples.clear()
                    dbfile = prepare(root, ["Responsive"], True)
                    base = f"http://127.0.0.1:{server.server_port}"
                    with sqlite3.connect(dbfile) as db:
                        tabs = [{"url": base + "/fixture"}]
                        session = {
                            "horizontal": layout != "sidebar",
                            "side_width": 220,
                            "tabs": tabs,
                            "active": 0,
                        }
                        if layout == "split":
                            tabs.append({"url": base + "/other"})
                            session.update(split=[0, 1], split_ratio=0.75)
                        db.execute("UPDATE session SET state=?", (json.dumps(session),))
                        db.execute(
                            "CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)"
                        )
                        db.execute(
                            "INSERT INTO browser_options VALUES('zoom', ?)", (zoom,)
                        )
                    with application(exe, root) as (_, hwnd):
                        scale = user.GetDpiForWindow(hwnd) / 96
                        wait(
                            lambda: abs(
                                samples.get("/fixture", (0, 0, False))[1] / scale
                                - zoom / 100
                            )
                            < 0.001,
                            "page zoom",
                        )
                        host = win32gui.FindWindowEx(hwnd, 0, "AerisPageHost", None)
                        bounds = win32gui.GetWindowRect(hwnd)
                        frame = bounds[2] - bounds[0] - win32gui.GetClientRect(host)[2]
                        dpr = samples["/fixture"][1]
                        if layout == "fractional":
                            approximate = frame + round(1366 * dpr)
                            assert abs(1366 * dpr - round(1366 * dpr)) > 0.001
                            user.SendMessageW(hwnd, 0x0231, 0, 0)
                            try:
                                for delta in (-2, -1, 0, 1, 2):
                                    assert (
                                        propose(hwnd, approximate + delta, 2)
                                        == approximate + delta
                                    )
                            finally:
                                user.SendMessageW(hwnd, 0x0232, 0, 0)
                            results[layout] = {
                                "pixelRatio": dpr,
                                "unrepresentableWidthSkipped": 1366,
                            }
                            continue
                        page_pixels = math.ceil(768 * dpr)
                        target = frame + (
                            math.ceil((page_pixels + 3) / 0.75)
                            if layout == "split"
                            else page_pixels
                        )
                        near = target + round(3 * scale)

                        def place(width):
                            win32gui.SetWindowPos(
                                hwnd,
                                0,
                                bounds[0],
                                bounds[1],
                                width,
                                bounds[3] - bounds[1],
                                0x14,
                            )

                        place(near)
                        wait(
                            lambda: samples["/fixture"][0] in range(769, 774),
                            "free programmatic width near the breakpoint",
                        )
                        assert propose(hwnd, near, 2) == near
                        user.SendMessageW(hwnd, 0x0231, 0, 0)  # WM_ENTERSIZEMOVE
                        try:
                            snapped = propose(hwnd, near, 2)
                            assert snapped < near, (
                                layout,
                                near,
                                snapped,
                                frame,
                                dpr,
                                samples,
                            )
                            for edge in [1, 4, 5, 7, 8]:
                                assert propose(hwnd, near, edge) == snapped
                            assert propose(hwnd, near, 3) == near
                            alt_bypass(hwnd, near)
                            beyond = target + math.ceil(8 * scale)
                            assert propose(hwnd, beyond, 2) == beyond
                            place(snapped)
                            wait(
                                lambda: samples["/fixture"] == (768, dpr, True),
                                "actual 768 CSS pixels and matching media query",
                            )
                        finally:
                            user.SendMessageW(hwnd, 0x0232, 0, 0)  # WM_EXITSIZEMOVE
                        assert propose(hwnd, near, 2) == near
                        results[layout] = {
                            "windowPixels": snapped,
                            "pageCss": samples["/fixture"][0],
                            "pixelRatio": dpr,
                        }
        finally:
            server.shutdown()
    return results


if __name__ == "__main__":
    print(json.dumps(verify(Path(sys.argv[1]).resolve())))
