"""Drag a newly discovered screenshot from the native Downloads panel to a local page."""

import base64
import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

from playwright.sync_api import sync_playwright
from verify_browser_controls import chord
from verify_browser_privacy import close_window
from verify_fullscreen import foreground
from verify_profile_clearing import menu
from verify_link_preview import user, wait, windows


def run(exe):
    class Site(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(b"""<title>Drop destination</title><body style="min-height:90vh">Drop screenshot here
<script>
document.ondragover=e=>e.preventDefault();
document.ondrop=async e=>{
  e.preventDefault();
  const f=e.dataTransfer.files[0];
  if (f) document.title=f.name+' '+Array.from(new Uint8Array(await f.arrayBuffer())).join(',');
};
</script>""")

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/"
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder:
            local = Path(folder)
            shots = local / "captures"
            shots.mkdir()
            (shots / "old.png").write_bytes(b"already present")
            appdata = local / "AerisPrototype"
            appdata.mkdir()
            with sqlite3.connect(appdata / "library.sqlite") as db:
                db.executescript("""
                    CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO desktop_settings VALUES('downloads_screenshots',1),('downloads.open',2),('updates.automatic',0);
                    CREATE TABLE screenshot_folder(id INTEGER PRIMARY KEY CHECK(id=1),path TEXT NOT NULL);
                """)
                db.execute("INSERT INTO screenshot_folder VALUES(1,?)", [str(shots)])
            db.close()
            env = dict(
                os.environ,
                LOCALAPPDATA=folder,
                WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1",
            )
            proc = subprocess.Popen([exe, "--open-full", url], env=env)
            try:
                hwnd = wait(
                    lambda: next(iter(windows(proc.pid, "AerisPrototypeWindow")), None),
                    "browser",
                )
                with sync_playwright() as pw:

                    def endpoint():
                        try:
                            with urllib.request.urlopen(
                                f"http://127.0.0.1:{port}/json/version", timeout=1
                            ) as resp:
                                return json.load(resp)["webSocketDebuggerUrl"]
                        except OSError:
                            return None

                    ctx = pw.chromium.connect_over_cdp(
                        wait(endpoint, "debugger")
                    ).contexts[0]

                    def find(title):
                        pages = ctx.pages
                        if pages:
                            pages[0].wait_for_timeout(30)
                        return next((p for p in ctx.pages if p.title() == title), None)

                    site = wait(lambda: find("Drop destination"), "drop site")
                    panel = chord(hwnd, ord("J"), lambda: find("Downloads"))
                    panel.locator("h1").wait_for()
                    with sqlite3.connect(appdata / "library.sqlite") as db:
                        db.execute(
                            "INSERT INTO completed_downloads(profile,path,bytes) VALUES(1,?,12)",
                            [str(local / "older.txt")],
                        )
                    db.close()
                    panel.get_by_text("older.txt", exact=True).wait_for()
                    capture = shots / "screenshot.png"
                    content = base64.b64decode(
                        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jSDsAAAAASUVORK5CYII="
                    )
                    capture.write_bytes(content)
                    card = panel.locator("article.capture")
                    card.wait_for()
                    assert (
                        card.count() == 1
                        and card.locator("strong").inner_text() == capture.name
                    )

                    assert (
                        panel.locator("article strong").first.inner_text()
                        == capture.name
                    )

                    def screen_point(page, selector):
                        x, y = page.locator(selector).evaluate("""el=>{
                            const r=el.getBoundingClientRect(), f=devicePixelRatio;
                            return [Math.round((screenX+r.x+r.width/2)*f),
                                    Math.round((screenY+r.y+r.height/2)*f)];
                        }""")
                        return wintypes.POINT(x, y)

                    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
                    user.WindowFromPoint.argtypes = [wintypes.POINT]
                    user.WindowFromPoint.restype = wintypes.HWND
                    original = wintypes.POINT()
                    user.GetCursorPos(ctypes.byref(original))
                    previous = user.GetForegroundWindow()
                    assert foreground(hwnd)
                    origin = screen_point(panel, "article.capture strong")
                    dest = screen_point(site, "body")

                    def inside(p):
                        return user.GetAncestor(user.WindowFromPoint(p), 2) == hwnd

                    assert inside(origin) and inside(dest), (
                        origin.x,
                        origin.y,
                        dest.x,
                        dest.y,
                    )
                    if user.GetAsyncKeyState(1) & 0x8000:
                        raise RuntimeError("Finish the current pointer gesture first.")
                    try:
                        assert user.SetCursorPos(origin.x, origin.y)
                        user.mouse_event(2, 0, 0, 0, 0)
                        try:
                            for i in range(1, 33):
                                point = wintypes.POINT(
                                    round(origin.x + (dest.x - origin.x) * i / 32),
                                    round(origin.y + (dest.y - origin.y) * i / 32),
                                )
                                if not inside(point):
                                    raise RuntimeError(
                                        "The fixture lost the drag target."
                                    )
                                user.SetCursorPos(point.x, point.y)
                                time.sleep(0.04)
                        finally:
                            user.mouse_event(4, 0, 0, 0, 0)
                        expected = capture.name + " " + ",".join(map(str, content))
                        wait(
                            lambda: site.title() == expected,
                            "native file and bytes reach page",
                        )
                    finally:
                        user.SetCursorPos(original.x, original.y)
                        if previous and user.IsWindow(previous):
                            user.SetForegroundWindow(previous)
                    assert capture.read_bytes() == content

                    # The floating destination also offers the draggable panel.
                    def panel_closed():
                        site.wait_for_timeout(30)
                        return panel.is_closed()

                    chord(hwnd, ord("J"), panel_closed)
                    with sqlite3.connect(appdata / "library.sqlite") as db:
                        db.execute(
                            "UPDATE desktop_settings SET value=1 WHERE key='downloads.open'"
                        )
                    db.close()
                    chord(
                        hwnd,
                        ord("J"),
                        lambda: next(iter(windows(proc.pid, "#32768")), None),
                    )
                    menu(proc.pid, hwnd, "Open screenshots in side panel")
                    panel = wait(lambda: find("Downloads"), "screenshots beside page")
                    card = panel.locator("article.capture")
                    card.wait_for()
                    capture.unlink()
                    card.wait_for(state="detached")
                    second = shots / "recent.png"
                    second.write_bytes(content)
                    card.wait_for()
                    with sqlite3.connect(appdata / "library.sqlite") as db:
                        db.execute(
                            "UPDATE desktop_settings SET value=0 WHERE key='downloads_screenshots'"
                        )
                    db.close()
                    card.wait_for(state="detached")
                    third = shots / "while-off.png"
                    third.write_bytes(content)
                    with sqlite3.connect(appdata / "library.sqlite") as db:
                        db.execute(
                            "UPDATE desktop_settings SET value=1 WHERE key='downloads_screenshots'"
                        )
                    db.close()
                    # Let the new baseline settle, then prove the next capture is the only one listed.
                    panel.wait_for_timeout(2400)
                    next_capture = shots / "after-enabling.png"
                    next_capture.write_bytes(content)
                    card.wait_for()
                    assert (
                        card.count() == 1
                        and card.locator("strong").inner_text() == next_capture.name
                    )
                    return dict(
                        existing_files_ignored=True,
                        new_capture_listed=True,
                        newest_capture_first=True,
                        floating_destination_reaches_panel=True,
                        disable_clears_list_and_reenable_ignores_existing=True,
                        native_drop_received_name_and_bytes=True,
                        source_retained=True,
                        removed_capture_disappears=True,
                    )
            finally:
                close_window(proc)
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    print(json.dumps(run(Path(sys.argv[1]).resolve()), indent=2))
