"""Exercise the floating player with an encrypted, locally generated WebM clip (requires cryptography)."""
import argparse
import base64
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import sqlite3
import tempfile
import threading

from comtypes.client import CreateObject, GetModule
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
import win32con
import win32gui
from verify_video_player import element, movie
from verify_link_preview import wait, windows
from verify_parked_tab_archive import debug_app


def encoded(value):
    return base64.urlsafe_b64encode(value).rstrip(b"=").decode("ascii")


@contextmanager
def encrypted_site():
    key_id = secrets.token_bytes(16)
    key = secrets.token_bytes(16)
    counter = secrets.randbits(63)

    def encrypt(frame):
        nonlocal counter
        iv = counter.to_bytes(8, "big")
        counter += 1
        cipher = Cipher(algorithms.AES(key), modes.CTR(iv + bytes(8))).encryptor()
        return b"\x01" + iv + cipher.update(frame) + cipher.finalize()

    aes_ctr = element("47e7", element("47e8", b"\x01"))
    encryption = element("5035", element("47e1", b"\x05") + element("47e2", key_id) + aes_ctr)
    encoding = element("6d80", element("6240", element("5033", b"\x01") + encryption))
    clip = movie(track_encoding=encoding, encode_frame=encrypt)
    document = """<title>Encrypted player</title><video id="clip" muted loop></video>
    <button id="open" onclick="document.querySelector('video').requestPictureInPicture()">Float video</button>
    <script>
    const video = document.querySelector('video');
    const utf8 = value => new TextEncoder().encode(JSON.stringify(value));
    async function start() {
        const access = await navigator.requestMediaKeySystemAccess('org.w3.clearkey', [{
            initDataTypes:['keyids'], videoCapabilities:[{contentType:'video/webm; codecs="vp8"'}]
        }]);
        const keys = await access.createMediaKeys();
        await video.setMediaKeys(keys);
        const session = keys.createSession();
        window.session = session;
        const kid = KID;
        const message = new Promise(resolve => session.addEventListener('message', resolve, {once:true}));
        await session.generateRequest('keyids', utf8({kids:[kid]}));
        await message;
        await session.update(utf8({keys:[{kty:'oct', kid, k:KEY}]}));
        video.src='/clip.webm';
        await video.play();
    }
    start().catch(error => document.title = error.name+' '+error.message);
    </script>""".replace("KID", json.dumps(encoded(key_id))).replace("KEY", json.dumps(encoded(key)))

    class Site(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path == "/clip.webm":
                body, mime = clip, "video/webm"
            elif self.path == "/frame":
                body, mime = document.encode(), "text/html"
            else:
                body = (f'<title>Player test</title><iframe allow="encrypted-media; autoplay; picture-in-picture" '
                        f'src="http://127.0.0.1:{self.server.server_port}/frame"></iframe>').encode()
                mime = "text/html"
            if self.path == "/clip.webm" and self.headers.get("Range"):
                start = int(self.headers["Range"].split("=")[1].split("-")[0])
                self.send_response(206)
                self.send_header("Content-Range", f"bytes {start}-{len(body)-1}/{len(body)}")
                body = body[start:]
            else:
                self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Accept-Ranges", "bytes")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            try:
                self.wfile.write(body)
            except (BrokenPipeError, ConnectionResetError):
                pass

        def log_message(self, *_):
            pass

    with ThreadingHTTPServer(("127.0.0.1", 0), Site) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield f"http://localhost:{server.server_port}/"
        finally:
            server.shutdown()


def accessible_controls(window):
    ui = GetModule("UIAutomationCore.dll")
    auto = CreateObject(ui.CUIAutomation, interface=ui.IUIAutomation)
    root = auto.ElementFromHandle(window)
    def control(name, role):
        condition = auto.CreateAndCondition(auto.CreatePropertyCondition(ui.UIA_NamePropertyId, name),
                                            auto.CreatePropertyCondition(ui.UIA_ControlTypePropertyId, role))
        return wait(lambda: root.FindFirst(ui.TreeScope_Descendants, condition), f"Windows accessibility: {name}")
    return control("Seek", ui.UIA_SliderControlTypeId).GetCurrentPattern(ui.UIA_RangeValuePatternId).QueryInterface(
        ui.IUIAutomationRangeValuePattern), control("Return to tab", ui.UIA_ButtonControlTypeId)


def verify(executable):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as folder, encrypted_site() as url:
        store = Path(folder) / "AerisPrototype"
        store.mkdir()
        with sqlite3.connect(store / "library.sqlite") as db:
            db.execute("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
            db.executemany("INSERT INTO desktop_settings VALUES(?,?)", [("welcome_complete", 1), ("updates.schedule", 0)])
        db.close()
        with debug_app(executable, folder, "--open-full", url) as (process, _, context):
            def article():
                context.cookies()
                return next((p for p in context.pages if p.url == url and p.title() == 'Player test'), None)
            page = wait(article, "test page")
            frame = page.frame_locator("iframe")
            video = frame.locator("#clip")
            def started():
                title = video.evaluate("v => v.ownerDocument.title")
                assert title == "Encrypted player", title
                return video.evaluate("v => v.currentTime > 0 && [...session.keyStatuses.values()].includes('usable')")
            try:
                wait(started, "encrypted playback with usable Clear Key")
            except AssertionError:
                print(video.evaluate("""v => ({ ready: v.readyState, paused: v.paused, title: document.title,
                    source: v.currentSrc, error: v.error?.message, time: v.currentTime,
                    visibility: document.visibilityState, keys: !!v.mediaKeys,
                    statuses: window.session ? [...session.keyStatuses.values()] : [] })"""))
                raise
            frame.get_by_role("button", name="Float video").click()
            player = wait(lambda: next(iter(windows(process.pid, "AerisFloatingVideo")), None), "floating window")
            controls = frame.get_by_role("group", name="Video controls")
            pause = controls.get_by_role("button", name="Pause", exact=True)
            pause.press("Space")
            wait(lambda: video.evaluate("v => v.paused"), "keyboard pause")
            left, top, right, bottom = win32gui.GetWindowRect(player)
            win32gui.SetWindowPos(player, None, 0, 0, right-left, bottom-top+88,
                                  win32con.SWP_NOMOVE | win32con.SWP_NOZORDER | win32con.SWP_NOACTIVATE)
            wait(lambda: video.evaluate("v => Math.abs(innerWidth / innerHeight - v.videoWidth / v.videoHeight) > .1"),
                 "freeform video window")
            assert frame.locator("canvas[data-silune-pip-ambient]").count() == 0
            seek = controls.get_by_role("slider", name="Seek")
            bubble = controls.locator(".bubble.show")
            def hover_seek():
                seek.hover()
                return bubble.is_visible()
            wait(hover_seek, "timestamp preview receives the pointer after Windows resizes the player")
            page.wait_for_timeout(150)
            assert not controls.locator("[data-pip-thumbnail]").get_attribute("src")
            native_seek, native_return = accessible_controls(player)
            def range_ready():
                return native_seek.CurrentMinimum == 0 and abs(native_seek.CurrentMaximum - 30) < .1
            try:
                wait(range_ready, "Windows accessibility exposes the loaded video duration")
            except AssertionError:
                print("UIA", native_seek.CurrentMinimum, native_seek.CurrentMaximum,
                      "HTML", seek.evaluate("e => [e.min, e.max]"),
                      "video", video.evaluate("v => [v.duration, v.seekable.length, v.seekable.length && v.seekable.end(0)]"))
                raise
            assert native_return.CurrentIsEnabled and native_return.CurrentIsKeyboardFocusable
            seek.press("Home")
            seek.press("ArrowUp")
            wait(lambda: abs(video.evaluate("v => v.currentTime") - 5) < .2, "five-second keyboard seek")
            wait(lambda: seek.get_attribute("aria-valuetext") == "0:05 of 0:30", "spoken time with duration")
            wait(lambda: abs(native_seek.CurrentValue - 5) < .2, "Windows accessibility reports five seconds")
            seek.press("ArrowDown")
            wait(lambda: video.evaluate("v => v.currentTime") < .2, "seek back to start")
            native_return.SetFocus()
            wait(lambda: native_return.CurrentHasKeyboardFocus, "assistive technology can focus Return")
            page.keyboard.press("Enter")
            wait(lambda: not windows(process.pid, "AerisFloatingVideo"), "keyboard return")
            video.evaluate("v => v.play()")
            wait(lambda: video.evaluate("v => v.mediaKeys && v.currentTime > .5"), "protected playback resumes")
    print("Encrypted cross-origin video, timestamp-only preview, keyboard seek and return passed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    args = parser.parse_args()
    verify(args.executable.resolve())
