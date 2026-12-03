"""Exercise zoom shortcuts, persistence and scoped Quit using disposable Windows profiles."""
import ctypes
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from verify_link_preview import wait, windows, user


def chord(hwnd, key, observed, *, shift=False):
    thread = user.GetWindowThreadProcessId(hwnd, None)
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    assert user.AttachThreadInput(caller, thread, True)
    before = (ctypes.c_ubyte * 256)()
    assert user.GetKeyboardState(before)
    try:
        keys = (ctypes.c_ubyte * 256).from_buffer_copy(before)
        keys[0x11] = keys[0xa2] = 0x80
        if shift:
            keys[0x10] = keys[0xa0] = 0x80
        assert user.SetKeyboardState(keys)
        user.PostMessageW(hwnd, 0x100, key, 1)
        return wait(observed, f"Ctrl+{key:02X}")
    finally:
        user.SetKeyboardState(before)
        user.AttachThreadInput(caller, thread, False)


@contextmanager
def application(exe, root, *args):
    proc = subprocess.Popen([exe, *args], env=dict(os.environ, LOCALAPPDATA=root))
    hwnd = None
    try:
        hwnd = wait(lambda: next(iter(windows(proc.pid, "AerisPrototypeWindow")), None), "browser")
        yield proc, hwnd
    finally:
        if proc.poll() is None:
            if hwnd:
                user.PostMessageW(hwnd, 0x10, 0, 0)
            try:
                proc.wait(6)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()


def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    observations = {}
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path.startswith("/sample?"):
                observations[self.headers["Host"].split(":")[0]] = float(self.path.partition("?")[2])
            body = b"""<title>Page zoom test</title><script>let old=0;setInterval(()=>{if(devicePixelRatio!==old){old=devicePixelRatio;fetch('/sample?'+old)}},75)</script>"""
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)
        def log_message(self, *_):
            pass
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    checks = {}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root, tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as other:
            data = Path(root) / "AerisPrototype"
            data.mkdir()
            dbpath = data / "library.sqlite"
            with sqlite3.connect(dbpath) as db:
                db.execute("CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                db.execute("INSERT INTO browser_options VALUES('zoom',135)")
                db.execute("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                db.execute("INSERT INTO workspace_settings VALUES('quit.confirm',1)")
            db.close()
            def url(host):
                return f"http://{host}:{server.server_port}/page"
            first = "127.0.0.1"
            with application(exe, root, "--open-full", url(first)) as (_, hwnd):
                scale = user.GetDpiForWindow(hwnd)/96
                def near(host, factor):
                    return abs(observations.get(host, 0)/scale-factor) < .012
                wait(lambda: near(first,1.35), "non-preset default")
                chord(hwnd, 0xbb, lambda: near(first, 1.485))
                chord(hwnd, 0xbb, lambda: near(first, 1.6335))
                chord(hwnd, 0xbd, lambda: near(first, 1.485))
                checks["geometric_shortcuts_and_custom_default"] = True
            observations.clear()
            with application(exe, root, "--open-full", url(first)) as (_, hwnd):
                wait(lambda: near(first, 1.485), "stored fractional site zoom")
                checks["site_zoom_survives_restart"] = True
                chord(hwnd, 0x30, lambda: near(first, 1.35))
                with sqlite3.connect(dbpath) as db:
                    assert not db.execute("SELECT 1 FROM site_zoom WHERE host=?", [first]).fetchall()
                db.close()
                checks["reset_follows_default_and_removes_override"] = True
                chord(hwnd, 0xbb, lambda: near(first, 1.485))
            with application(exe, root, "--open-full", url("localhost")) as (ordinary, hwnd):
                wait(lambda: near("localhost", 1.35), "independent hostname")
                checks["different_host_keeps_default"] = True
                with application(exe, root, "--private") as (private, private_hwnd), application(exe, other) as (foreign, _):
                    dialog = lambda: next(iter(windows(private.pid,"#32770")),None)
                    box = chord(private_hwnd, ord("Q"), dialog)
                    assert (user.SendMessageW(box, 0x400, 0, 0) & 0xffff) == 2
                    user.PostMessageW(box, 0x111, 2, 0)
                    wait(lambda: not dialog(), "cancel quit")
                    assert all(p.poll() is None for p in (ordinary, private, foreign))
                    checks["quit_cancel_is_default_and_preserves_windows"] = True
                    box = chord(private_hwnd, ord("Q"), dialog)
                    user.PostMessageW(box, 0x111, 1, 0)
                    assert private.wait(12)==0 and ordinary.wait(12)==0 and foreign.poll() is None
                    checks["confirmed_quit_groups_ordinary_and_private_windows_by_data_folder"] = True
    finally:
        server.shutdown()
        server.server_close()
    return checks

if __name__ == "__main__":
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve()))))
