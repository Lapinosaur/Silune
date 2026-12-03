"""Invoke the genuine WebView2 video context menu and check the native handover."""
import argparse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import threading
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from native_context_menu import invoke_context_item

from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_video_player import movie


def verify(executable, vlc_directory, mp4):
    class FixtureHandler(SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        root = Path(temp)
        (root / "clip.webm").write_bytes(movie())
        filename = "clip.webm"
        if mp4:
            filename = "clip.mp4"
            subprocess.run([
                str(vlc_directory / "vlc.exe"), "--intf=dummy", "--no-one-instance", "--ignore-config",
                "--no-media-library", "clip.webm",
                "--sout=#transcode{vcodec=h264,vb=450,acodec=none}:std{access=file,mux=mp4,dst=clip.mp4}",
                "vlc://quit"
            ], cwd=temp, env=dict(os.environ, APPDATA=temp), timeout=60, check=True,
               creationflags=subprocess.CREATE_NO_WINDOW)
            assert (root / filename).read_bytes()[4:8] == b"ftyp"
        (root / "index.html").write_text(
            f'<title>Video menu</title><video autoplay controls muted width="300" src="/{filename}"></video>',
            encoding="utf-8")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with ThreadingHTTPServer(("127.0.0.1", 0), partial(FixtureHandler, directory=temp)) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            url = f"http://127.0.0.1:{server.server_port}/index.html"
            try:
                with (
                    patch.dict(os.environ, SILUNE_VLC_DIRECTORY=str(vlc_directory),
                               WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}"),
                    application(str(executable), temp, "--open-full", url) as (process, _),
                    sync_playwright() as pw
                ):
                    def connect():
                        try:
                            return pw.chromium.connect_over_cdp(f"http://127.0.0.1:{port}", timeout=800)
                        except Exception:
                            return None

                    browser = wait(connect, "fixture debugging endpoint")
                    page = browser.contexts[0].pages[0]
                    page.wait_for_url(url)
                    page.wait_for_function("document.querySelector('video').currentTime > .2")
                    page.locator("video").click(button="right", position={"x": 60, "y": 30})
                    wait(lambda: invoke_context_item("Play in Silune"), "Play in Silune menu item")
                    player = wait(lambda: next(iter(windows(process.pid, "SiluneVideoPlayer")), None),
                                  "native decoder window")
                    page.wait_for_function("document.querySelector('video').paused")
                    user.SendMessageW(user.GetDlgItem(player, 1), 0xF5, 0, 0)
                    page.wait_for_function("!document.querySelector('video').paused")
                    wait(lambda: not windows(process.pid, "SiluneVideoPlayer"), "native player returned")
            finally:
                server.shutdown()
    return {f"native_{filename.split('.')[-1]}_context_command": True}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("executable", type=Path)
    parser.add_argument("vlc_directory", type=Path)
    parser.add_argument("--mp4", action="store_true", help="Transcode the fixture to H.264 in MP4 first.")
    args = parser.parse_args()
    print(json.dumps(verify(args.executable.resolve(), args.vlc_directory.resolve(), args.mp4), indent=2))
