"""Exercise hover, page hit priority, pinning, and clipping on both sidebar edges."""

import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
import time
from urllib.parse import urlsplit

from verify_browser_controls import application, chord
from verify_fullscreen import foreground
from verify_link_preview import user, wait, windows


def verify(exe, right, reduced=False):
    widths = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            req = urlsplit(self.path)
            if req.path == "/width":
                widths.append(int(req.query))
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"""<style>body{margin:0}button{position:fixed;top:0;height:50%;width:35px}
                .left{left:0}.right{right:0}</style><button class=left>Left</button><button class=right>Right</button>
                <script>
                for(const side of ["left","right"]) {
                    const host=document.createElement("div");
                    host.style.cssText="position:fixed;top:50%;height:14%;width:35px;"+side+":0";
                    document.body.append(host);
                    const action=document.createElement("button");
                    action.style.cssText="width:100%;height:100%";
                    action.textContent=side;
                    host.attachShadow({mode:"open"}).append(action);
                }
                let w=0;setInterval(()=>{if(innerWidth!==w){w=innerWidth;fetch('/width?'+w)}},35)</script>""")

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    old = wintypes.POINT()
    user.GetCursorPos(ctypes.byref(old))
    active = user.GetForegroundWindow()
    gdi = ctypes.windll.gdi32
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            data = Path(root) / "AerisPrototype"
            data.mkdir()
            with sqlite3.connect(data / "library.sqlite") as db:
                db.executescript("""
                    CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO visual_preferences VALUES('sidebar.hides',1),('sidebar.slides',1);
                    CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                """)
                db.execute(
                    "INSERT INTO visual_preferences VALUES('tabs.layout',?)",
                    [int(right)],
                )
                db.execute(
                    "INSERT INTO session VALUES(1,?)",
                    [
                        json.dumps(
                            {
                                "active": 0,
                                "tabs": [
                                    {"url": f"http://127.0.0.1:{server.server_port}/"}
                                ],
                                "side_width": 240,
                            }
                        )
                    ],
                )
            db.close()
            arguments = ["--force-prefers-reduced-motion"] if reduced else []
            with application(exe, root, *arguments) as (proc, hwnd):
                wait(lambda: widths, "page rendered")
                host = wait(
                    lambda: next(iter(windows(proc.pid, "AerisPageHost", hwnd)), None),
                    "host",
                )
                scale = user.GetDpiForWindow(hwnd) / 96
                assert foreground(hwnd)
                client = wintypes.RECT()
                assert user.GetClientRect(hwnd, ctypes.byref(client))

                def place(distance, y):
                    x = (
                        client.right - round(distance * scale)
                        if right
                        else round(distance * scale)
                    )
                    xy = wintypes.POINT(x, round(client.bottom * y))
                    assert user.ClientToScreen(hwnd, ctypes.byref(xy))
                    assert user.SetCursorPos(xy.x, xy.y)

                def geometry():
                    r = wintypes.RECT()
                    assert user.GetWindowRect(host, ctypes.byref(r))
                    return r.left, r.top, r.right, r.bottom

                def inset():
                    r = wintypes.RECT()
                    region = gdi.CreateRectRgn(0, 0, 0, 0)
                    try:
                        assert user.GetWindowRgn(host, region) > 0
                        gdi.GetRgnBox(region, ctypes.byref(r))
                    finally:
                        gdi.DeleteObject(region)
                    hr = geometry()
                    return (hr[2] - hr[0] - r.right if right else r.left) / scale

                place(330, 0.7)
                wait(lambda: inset() < 4, "hidden")
                prior = geometry()
                initial = widths[-1]
                checkpoint = len(widths)
                place(22, 0.3)
                time.sleep(0.5)
                assert inset() < 4, "A website button owns its edge"
                place(22, 0.58)
                time.sleep(0.4)
                assert inset() < 4, "A control in an open shadow tree owns its edge"
                place(22, 0.7)
                wait(lambda: inset() > 200, "unoccupied edge reveals column")
                assert geometry() == prior
                place(145, 0.65)
                time.sleep(0.15)
                assert inset() > 200
                place(340, 0.7)
                wait(lambda: inset() < 4, "return to page")
                assert geometry() == prior and all(
                    w == initial for w in widths[checkpoint:]
                )
                place(2, 0.3)
                try:
                    wait(lambda: inset() > 200, "true edge overrides page button")
                except AssertionError as error:
                    here = wintypes.POINT()
                    user.GetCursorPos(ctypes.byref(here))
                    user.ScreenToClient(hwnd, ctypes.byref(here))
                    raise AssertionError(
                        (
                            right,
                            here.x,
                            here.y,
                            client.right,
                            client.bottom,
                            inset(),
                            geometry(),
                            user.GetForegroundWindow() == hwnd,
                        )
                    ) from error
                chord(hwnd, ord("S"), lambda: geometry() != prior)
                place(340, 0.7)
                wait(lambda: widths[-1] < initial - 120, "pinned column reserves room")
                time.sleep(0.35)
                assert geometry() != prior
                chord(hwnd, ord("S"), lambda: geometry() == prior)
                wait(
                    lambda: widths[-1] == initial and inset() < 4,
                    "unpin restores viewport",
                )
                return {
                    "hover_keeps_dom_viewport_and_hwnd": True,
                    "website_button_priority": True,
                    "shadow_control_priority": True,
                    "blank_band_and_true_edge_reveal": True,
                    "leave_retracts": True,
                    "keep_open_shortcut_and_restore": True,
                }
    finally:
        user.SetCursorPos(old.x, old.y)
        if active and user.IsWindow(active):
            user.SetForegroundWindow(active)
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    exe = Path(sys.argv[1]).resolve()
    print(
        json.dumps(
            {
                edge: verify(exe, edge == "right", "--reduce-motion" in sys.argv[2:])
                for edge in ("left", "right")
            },
            indent=2,
        )
    )
