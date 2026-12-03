"""Verify native hover cards against a local site in a disposable Windows profile."""

import ctypes
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
import time

import win32gui
import win32process
from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_fullscreen import foreground, monitors, position_window
from verify_tab_rows import message, prepare


def run(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.path == "/poster.png":
                from io import BytesIO
                from PIL import Image

                buf = BytesIO()
                Image.new("RGB", (80, 50), (240, 32, 170)).save(buf, format="PNG")
                data, kind = buf.getvalue(), "image/png"
            elif self.path == "/embedded":
                data, kind = f"<iframe src='http://localhost:{self.server.server_port}/form'></iframe>".encode(), "text/html"
            elif self.path == "/form":
                data, kind = b"<select><option>First<option>Second</select><textarea></textarea>", "text/html"
            else:
                data = b"""<!doctype html><title>Document</title>
                    <meta property="og:title" content="Fixture article">
                    <meta name="description" content="A local tab preview fixture.">
                    <meta property="og:image" content="/poster.png">
                    <body style="background:#233748">Local article<script>addEventListener("load",()=>fetch("/ready"))</script>"""
                if self.path == "/article" and "--sleep" in sys.argv[2:]:
                    data += b"<iframe src='/embedded'></iframe>"
                if self.path == "/parked":
                    data = data.replace(b"Fixture article", b"Parked article")
                kind = "text/html"
            self.send_response(200)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *args):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        base = f"http://127.0.0.1:{server.server_port}"
        results = {}
        try:
            for side in ["top", "left", "right"]:
                with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
                    dbfile = prepare(root, ["Article", "Parked"], True)
                    with sqlite3.connect(dbfile) as db:
                        state = {
                            "horizontal": side == "top",
                            "active": 0,
                            "side_width": 210,
                            "tabs": [
                                {"url": base + "/article", "title": "Article"},
                                {
                                    "url": (
                                        base.replace("127.0.0.1", "localhost")
                                        if side == "left"
                                        else base
                                    )
                                    + "/parked",
                                    "title": "Parked",
                                    "last_viewed": int(time.time()) - 25210,
                                },
                            ],
                        }
                        db.execute("UPDATE session SET state=?", (json.dumps(state),))
                        db.execute(
                            "INSERT INTO visual_preferences VALUES('tabs.layout',?)",
                            (int(side == "right"),),
                        )
                        db.execute(
                            "INSERT INTO workspace_settings VALUES('tabs.lazy',1),('tabs.sleep.pace',3)"
                        )
                    requests.clear()
                    with application(exe, root) as (proc, hwnd):
                        wait(lambda: "/ready" in requests, "active document ready")
                        host = wait(
                            lambda: win32gui.FindWindowEx(
                                hwnd, 0, "AerisPageHost", None
                            ),
                            "web content",
                        )
                        position_window(hwnd, monitors()[-1])
                        if user.GetForegroundWindow():
                            assert foreground(hwnd)
                        scale = user.GetDpiForWindow(hwnd) / 96
                        size = win32gui.GetClientRect(hwnd)[2] / scale
                        x = 115 if side != "right" else size - 72
                        active = (x, 24 if side == "top" else 65)

                        def hover(point, predicate, label):
                            deadline = time.monotonic() + 7
                            caption = ""
                            while time.monotonic() < deadline:
                                px, py = (round(v * scale) for v in point)
                                user.PostMessageW(
                                    hwnd, 0x200, 0, (px & 65535) | ((py & 65535) << 16)
                                )
                                # The real cursor stays with the user. Deliver the dwell timer
                                # before the OS reports that the simulated cursor left the window.
                                user.PostMessageW(hwnd, 0x113, 3, 0)
                                # The test desktop has no physical cursor. Windows can send
                                # WM_MOUSELEAVE between two Python calls. The last presented
                                # card retains its caption and bounds when it is hidden.
                                cards = []

                                def find_card(h, _):
                                    if (
                                        win32gui.GetClassName(h) == "AerisGlance"
                                        and win32process.GetWindowThreadProcessId(h)[1]
                                        == proc.pid
                                    ):
                                        cards.append(h)

                                win32gui.EnumWindows(find_card, None)
                                for h in cards:
                                    caption = win32gui.GetWindowText(h)
                                    if (
                                        predicate(caption)
                                        and win32gui.GetWindowRect(h)[2]
                                        - win32gui.GetWindowRect(h)[0]
                                        > 50
                                    ):
                                        return h, caption
                                time.sleep(0.02)
                            raise AssertionError(
                                (
                                    side,
                                    label,
                                    caption,
                                    point,
                                    requests,
                                    hwnd,
                                    user.GetForegroundWindow(),
                                    proc.poll(),
                                    user.IsHungAppWindow(hwnd),
                                )
                            )

                        card, caption = hover(
                            active,
                            lambda s: "Fixture article" in s
                            and "A local tab preview fixture." in s
                            and "MB" in s,
                            "metadata and measured RAM",
                        )
                        wait(
                            lambda: "/poster.png" in requests,
                            "declared image fetched on hover",
                        )
                        assert "Viewing now" in caption, caption
                        l, t, r, b = win32gui.GetWindowRect(card)
                        pl, pt, pr, pb = win32gui.GetWindowRect(host)
                        assert pl <= l < r <= pr and pt <= t < b <= pb, (
                            side,
                            (l, t, r, b),
                            (pl, pt, pr, pb),
                        )
                        if side == "top":
                            assert t - pt < 15 * scale
                        if side == "left":
                            assert l - pl < 15 * scale
                        if side == "right":
                            assert pr - r < 15 * scale
                        if side != "top":
                            _, lazy = hover(
                                (x, 96),
                                lambda s: "Parked" in s,
                                "unloaded background tab",
                            )
                            assert (
                                "7h ago" in lazy and "No renderer allocated" in lazy
                            ), lazy
                            assert "/parked" not in requests, requests
                        if side == "left":
                            message(hwnd, 0x201, (x, 96), scale, 1)
                            message(hwnd, 0x202, (x, 96), scale)
                            _, second = hover(
                                (x, 96),
                                lambda s: "Parked article" in s and "MB" in s,
                                "second site memory",
                            )
                            results["second_site"] = second.splitlines()[-1]
                        if side == "right" and "--sleep" in sys.argv[2:]:

                            def select(point):
                                message(hwnd, 0x201, point, scale, 1)
                                message(hwnd, 0x202, point, scale)

                            select((x, 96))
                            wait(
                                lambda: "/parked" in requests,
                                "background page becomes active",
                            )
                            assert requests.count("/form") == 1
                            start = time.monotonic()
                            time.sleep(56)
                            _, before = hover(
                                active,
                                lambda s: "Fixture article" in s and "Last viewed" in s,
                                "before sleep deadline",
                            )
                            assert "Sleeping" not in before, before
                            while time.monotonic() - start < 85:
                                _, after = hover(
                                    active,
                                    lambda s: "Fixture article" in s
                                    and "Last viewed" in s,
                                    "background card",
                                )
                                if "Sleeping" in after:
                                    break
                                time.sleep(0.35)
                            assert "Sleeping" in after and "MB" in after, after
                            results["sleep"] = after.splitlines()[-2:]
                            select(active)
                            _, awake = hover(
                                active,
                                lambda s: "Fixture article" in s and "Viewing now" in s,
                                "resumed tab",
                            )
                            assert (
                                "Sleeping" not in awake
                                and requests.count("/article") == 1
                                and requests.count("/form") == 1
                            )
                        message(hwnd, 0x2A3, (0, 0), scale)
                        wait(
                            lambda: not windows(proc.pid, "AerisGlance"),
                            "card dismissed",
                        )
                        results[side] = caption.splitlines()[-1]
        finally:
            server.shutdown()
            worker.join()
        return results


if __name__ == "__main__":
    previous = user.GetForegroundWindow()
    try:
        print(json.dumps(run(Path(sys.argv[1]).resolve())))
    finally:
        if previous and user.IsWindow(previous):
            foreground(previous)
