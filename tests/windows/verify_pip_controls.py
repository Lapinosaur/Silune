"""Open PiP from a real cross-origin frame and check Silune's controls and thumbnails."""

import io
import os
import socket
import sys
import tempfile
import threading
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest.mock import patch

from PIL import Image
from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from pip_geometry import verify_geometry
from verify_video_player import movie
from verify_windows_setup import endpoint


def verify_captions(frame, video):
    video.evaluate("""v => {
        const container = document.createElement('div');
        container.className = 'jw-captions';
        container.innerHTML = '<div class="jw-text-track-cue">First line<br>Second line</div>';
        v.after(container);
    }""")
    overlay = frame.locator(".site-captions")
    wait(lambda: overlay.text_content() == "First line\nSecond line", "multiline site captions")
    source = frame.locator(".jw-captions")
    source.evaluate("node => node.firstChild.textContent = 'Next caption'")
    wait(lambda: overlay.text_content() == "Next caption", "live caption update")
    source.evaluate("node => node.hidden = true")
    wait(lambda: overlay.text_content() == "", "disabled site captions")
    source.evaluate("node => node.remove()")
    video.evaluate("""v => {
        const track = v.addTextTrack('subtitles', 'Fixture', 'en');
        track.addCue(new VTTCue(0, 30, 'Native subtitles'));
        track.mode = 'showing';
    }""")
    wait(lambda: overlay.text_content() == "Native subtitles", "active WebVTT cue")
    overlay.locator("span").wait_for(state="visible")
    image = Image.open(io.BytesIO(overlay.locator("span").screenshot())).convert("RGB")
    assert sum(min(pixel) > 210 for pixel in image.getdata()) > 8, "caption glyphs painted"
    video.evaluate("v => v.textTracks[0].mode = 'disabled'")
    wait(lambda: overlay.text_content() == "", "native captions switched off")


def verify(exe):
    clip = movie(((225, 35, 25), (30, 200, 70), (24, 55, 235)))

    class Fixture(BaseHTTPRequestHandler):
        def do_GET(self):
            status = 200
            headers = {}
            mime = "text/html"
            if self.path == "/clip.webm":
                mime = "video/webm"
                body = clip
                if partial := self.headers.get("Range"):
                    start = int(partial.split("=")[1].split("-")[0] or "0")
                    body = clip[start:]
                    status = 206
                    headers["Content-Range"] = f"bytes {start}-{len(clip)-1}/{len(clip)}"
                headers["Accept-Ranges"] = "bytes"
            elif self.path == "/frame":
                body = b"""<title>Video fixture</title><video id="clip" muted autoplay loop src="/clip.webm"></video>
                    <button onclick="document.querySelector('video').requestPictureInPicture()">Open player</button>"""
            else:
                body = (f'<title>Article</title><h1>Article</h1><iframe style="width:80vw;height:60vh" '
                        f'allow="autoplay; picture-in-picture" src="http://127.0.0.1:{self.server.server_port}/frame"></iframe>').encode()
            self.send_response(status)
            for name, value in headers.items():
                self.send_header(name, value)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            try:
                self.wfile.write(body)
            except (ConnectionResetError, BrokenPipeError):
                pass

        def log_message(self, *_):
            pass

    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server, ExitStack() as cleanup:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        cleanup.callback(server.shutdown)
        address = f"http://localhost:{server.server_port}/"
        flags = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --mute-audio"
        with (
            tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as profile,
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
            application(str(exe), profile, "--open-full", address) as (app, hwnd),
            sync_playwright() as pw,
        ):
            ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "fixture debugger")).contexts[0]
            def article():
                for candidate in ctx.pages:
                    if candidate.url == address:
                        return candidate
                if ctx.pages:
                    ctx.pages[0].wait_for_timeout(50)

            page = wait(article, "article document")
            frame = page.frame_locator("iframe").first
            video = frame.locator("#clip")
            wait(lambda: video.evaluate("v=>v.currentTime>0"), "fixture playback")
            frame.get_by_role("button", name="Open player").click()
            wait(lambda: windows(app.pid, "AerisFloatingVideo"), "Silune PiP from site button")
            controls = frame.get_by_role("group", name="Video controls")
            wait(lambda: video.evaluate(
                "v => Math.abs(innerHeight - innerWidth * v.videoHeight / v.videoWidth) <= 2"
            ), "PiP reached its initial media aspect ratio")
            pause = controls.get_by_role("button", name="Pause", exact=True)
            def pointer_reaches(button):
                wait(lambda: page.evaluate("""() => {
                    const r = document.querySelector('iframe').getBoundingClientRect();
                    return Math.abs(r.x) < 1 && Math.abs(r.y) < 1
                        && Math.abs(r.width - innerWidth) < 2 && Math.abs(r.height - innerHeight) < 2;
                }"""), "embedded frame fills the current PiP window")
                button.evaluate("""b => {
                    delete b.dataset.pointerReady;
                    b.addEventListener('pointermove', e => {
                        if (e.isTrusted) b.dataset.pointerReady = 'true';
                    }, {once:true});
                }""")
                def ready():
                    button.hover()
                    return button.get_attribute("data-pointer-ready") == "true"
                wait(ready, "pointer reaches the control in the current PiP session")
            pointer_reaches(pause)
            pause.click()
            wait(lambda: video.evaluate("v=>v.paused"), "main video paused")
            verify_geometry(next(iter(windows(app.pid, "AerisFloatingVideo"))), frame, video)
            verify_captions(frame, video)
            current = video.evaluate("v=>v.currentTime")
            transport = [
                controls.get_by_role("button", name=name, exact=True).bounding_box()
                for name in ("Back 10 seconds", "Play", "Forward 10 seconds")
            ]
            assert all(transport)
            assert transport[0]["x"] < transport[1]["x"] < transport[2]["x"]
            assert len({box["y"] for box in transport}) == 1
            assert controls.get_by_role("button", name="Minimize player").count() == 0
            assert controls.get_by_role("button", name="Return to tab").evaluate(
                "b => getComputedStyle(b).backgroundColor === 'rgba(0, 0, 0, 0)'"
            )
            seek = controls.get_by_role("slider", name="Seek", exact=True)
            bounds = seek.bounding_box()
            assert bounds and seek.evaluate("e=>getComputedStyle(e).cursor") == "pointer"
            for fraction, channel in [(0.16, 0), (0.8, 2)]:
                seek.hover(position={"x": int(bounds["width"] * fraction), "y": bounds["height"] / 2})
                preview = controls.locator("[data-pip-thumbnail]")
                preview.wait_for(state="visible")
                wait(lambda: preview.evaluate("(v,t)=>Math.abs(v.currentTime-t)<1&&!v.seeking", fraction * 30),
                     "thumbnail at hovered position")
                image = Image.open(io.BytesIO(preview.screenshot())).convert("RGB")
                color = image.getpixel((image.width // 2, image.height // 2))
                assert color[channel] > 160 and color[channel] == max(color), color
                assert video.evaluate("v=>v.paused") and abs(video.evaluate("v=>v.currentTime") - current) < .1
            seek.click(position={"x": int(bounds["width"] * .5), "y": bounds["height"] / 2})
            wait(lambda: abs(video.evaluate("v=>v.currentTime") - 15) < 1, "clicked seek")
            controls.get_by_role("button", name="Back 10 seconds").click()
            wait(lambda: abs(video.evaluate("v=>v.currentTime") - 5) < 1, "rewind")
            controls.get_by_role("button", name="Forward 10 seconds").click()
            wait(lambda: abs(video.evaluate("v=>v.currentTime") - 15) < 1, "forward")
            sound = controls.get_by_role("button", name="Unmute", exact=True)
            sound.click()
            sound = controls.get_by_role("button", name="Mute", exact=True)
            sound.hover()
            volume = controls.get_by_role("slider", name="Volume", exact=True)
            volume.wait_for(state="visible")
            rect = volume.bounding_box()
            assert rect["x"] + rect["width"] <= sound.bounding_box()["x"] + 1
            volume.hover()
            volume.focus()
            original_volume = video.evaluate("v=>v.volume")
            volume.press("ArrowLeft")
            wait(lambda: video.evaluate("v=>v.volume") < original_volume, "keyboard volume")
            close = controls.get_by_role("button", name="Close player")
            close.hover()
            assert close.evaluate("e=>parseFloat(getComputedStyle(e).borderTopLeftRadius)>0")
            wait(lambda: close.evaluate(r"""e=>{
                const [r,g,b]=getComputedStyle(e).backgroundColor.match(/[\d.]+/g).map(Number);
                return r>g*1.5 && r>b*1.5;
            }"""), "danger color on close hover")
            user.ShowWindow(hwnd, 6)  # SW_MINIMIZE
            assert user.IsIconic(hwnd)
            controls.get_by_role("button", name="Return to tab").click()
            wait(lambda: not windows(app.pid, "AerisFloatingVideo"), "return to the page")
            wait(lambda: not user.IsIconic(hwnd), "Return restores the source window")
            assert page.url == address and video.evaluate("v=>v.isConnected")
            assert abs(video.evaluate("v=>v.currentTime") - 15) < 1
            frame.get_by_role("button", name="Open player").click()
            wait(lambda: windows(app.pid, "AerisFloatingVideo"), "reopened player")
            pointer_reaches(close)
            close.click()
            wait(lambda: not windows(app.pid, "AerisFloatingVideo"), "closed player")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
    print("Cross-origin site PiP, two thumbnail colors, hover, seek, volume and return passed.")
