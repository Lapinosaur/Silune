"""Compare address-line pixels with independently varied URL prefixes, middles and suffixes."""

import ctypes
import json
import sqlite3
import tempfile
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sys
from threading import Thread
import time

import numpy as np
from verify_address_line import bounds, shortcut, value
from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_tab_icons import captured


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<!doctype html><title>Address fixture</title>")

    def log_message(self, *_):
        pass


def run(exe):
    with (
        ThreadingHTTPServer(("127.0.0.1", 0), Page) as server,
        ExitStack() as cleanup,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root,
    ):
        Thread(target=server.serve_forever, daemon=True).start()
        cleanup.callback(server.shutdown)
        directory = Path(root) / "AerisPrototype"
        directory.mkdir()

        def url(host, middle, suffix):
            return f"http://{host}:{server.server_port}/" + middle * 100 + "/" + suffix

        addresses = [
            url("127.0.0.1", "a", "123456789"),
            url("127.0.0.1", "b", "123456789"),
            url("127.0.0.1", "b", "987654321"),
            url("localhost", "b", "987654321"),
        ]
        with sqlite3.connect(directory / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('address.shown',1),('look.system',0),('look.manualDark',1),('motion.instant',1);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                """)
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [
                    json.dumps(
                        dict(
                            active=0,
                            side_width=190,
                            dark=True,
                            tabs=[dict(url=addresses[0])],
                        )
                    )
                ],
            )
        with application(exe, root) as (proc, hwnd):

            def edit():
                return next(iter(windows(proc.pid, "Edit", hwnd)), None)

            def wait_address(address):
                field = shortcut(hwnd, "L", edit)
                wait(lambda: value(field) == address, "full untruncated address")
                start, end = ctypes.c_uint(), ctypes.c_uint()
                user.SendMessageW(field, 0xB0, ctypes.byref(start), ctypes.byref(end))
                assert (start.value, end.value) == (0, len(address))
                user.PostMessageW(field, 0x100, 27, 1)
                wait(lambda: not edit(), "Escape dismisses editing")

            def captured_line():
                scale = user.GetDpiForWindow(hwnd) / 96

                def text(frame):
                    # The fixture uses a dark theme. Only the light address glyphs are retained.
                    return (
                        frame[
                            round(56 * scale) : round(76 * scale),
                            round(20 * scale) : round(148 * scale),
                            :3,
                        ].mean(axis=2)
                        > 86
                    )

                snap = captured(hwnd, False, lambda frame: text(frame).sum() > 60)
                return text(snap)

            def click(x, y):
                scale = user.GetDpiForWindow(hwnd) / 96
                coords = round(x * scale) | (round(y * scale) << 16)
                for msg, key in [(0x201, 1), (0x202, 0)]:
                    user.PostMessageW(hwnd, msg, key, coords)

            wait_address(addresses[0])
            original = captured_line()
            checks = {}
            last = original
            for name, address in zip(
                ("unchanged_ends", "changed_suffix", "changed_prefix"), addresses[1:]
            ):
                click(40, 66)
                field = wait(edit, "pointer opens inline edit")
                er, wr = bounds(field), bounds(hwnd)
                assert er.top - wr.top < 110 and er.left - wr.left < 45
                user.SendMessageW(field, 0x0C, 0, ctypes.c_wchar_p(address))
                user.PostMessageW(field, 0x100, 13, 1)
                wait(lambda: not edit(), "address submitted")
                time.sleep(0.35)
                wait_address(address)
                current = captured_line()
                half = current.shape[1] // 2
                diff = last != current
                changes = [int(diff[:, :half].sum()), int(diff[:, half:].sum())]
                if name == "unchanged_ends":
                    assert sum(changes) < 8, (name, changes)
                elif name == "changed_suffix":
                    assert changes[0] < 8 and changes[1] > 30, (name, changes)
                else:
                    assert changes[0] > 15, (name, changes)
                checks[name] = changes
                last = current
            return {
                "glyph_pixel_changes_left_right": checks,
                "full_addresses_selected_with_ctrl_l": len(addresses),
                "inline_click_and_escape": True,
            }


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
