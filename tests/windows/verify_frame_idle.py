"""Exercise idle policy in nested documents using real WebView2 tabs and temporary profiles."""
import io
import wave
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sys
import tempfile
import threading
import time

from verify_browser_controls import chord
from verify_file_download_archive import seed
from verify_parked_tab_archive import debug_app, page_with_title, wait
from verify_twin_archive import ARGS


class Documents(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        if self.path == "/silence.wav":
            data = io.BytesIO()
            with wave.open(data, "wb") as wav:
                wav.setparams((1, 1, 8000, 0, "NONE", "not compressed"))
                wav.writeframes(bytes([128]) * 8000)
            self.send_header("Content-Type", "audio/wav")
            self.send_header("Content-Length", str(len(data.getvalue())))
            self.end_headers()
            self.wfile.write(data.getvalue())
            return
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        if self.path == "/loading":
            self.server.requested.set()
            self.server.release_response.wait(30)
            body = "<textarea></textarea>"
        elif self.path == "/leaf":
            body = "<textarea></textarea><select><option disabled>X<option>A<option>B</select>"
        elif self.path == "/branch":
            body = f"<iframe allow='microphone' src='http://localhost:{self.server.server_port}/leaf'></iframe>"
        else:
            name = self.path[1:]
            body = f"<title>{name}</title><iframe allow='microphone' src='/branch'></iframe>"
        self.wfile.write(("<!doctype html>" + body).encode())

    def log_message(self, *_):
        pass


def start_microphone(frame):
    frame.evaluate("""async () => {
        window.stream = await Promise.race([navigator.mediaDevices.getUserMedia({audio:true}),
            new Promise((_, reject) => setTimeout(() => reject(Error('microphone grant timed out')), 6000))]);
    }""")


def run(exe, server, activity):
    base = f"http://127.0.0.1:{server.server_port}"
    now = int(time.time())
    probe = (Path(__file__).resolve().parents[2] / "target/web/tab-safe-to-rest.js").read_text("utf8")
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        clock = root / "split-clock"
        clock.write_text(str(now))
        urls = [base + "/Clean", base + "/Busy"]
        with seed(root, [{"url": url, "touched": now} for url in urls]) as db:
            with debug_app(exe, tmp, *ARGS, browser_flags="--use-fake-device-for-media-stream") as (_, hwnd, ctx):
                clean = wait(lambda: page_with_title(ctx, "Clean"), "clean tab")
                inner = clean.frame_locator("iframe").frame_locator("iframe")
                inner.locator("select").wait_for()
                assert inner.locator("select").evaluate("() => " + probe.rstrip().rstrip(";")), "untouched dropdown blocked expiry"
                busy = chord(hwnd, ord("2"), lambda: page_with_title(ctx, "Busy"))
                inner = busy.frame_locator("iframe").frame_locator("iframe")
                field = inner.locator("textarea")
                field.wait_for()
                frame = next(f for f in busy.frames if f.url.endswith("/leaf"))
                leaf_origin = base.replace("127.0.0.1", "localhost")
                assert frame.url.startswith(leaf_origin + "/")
                assert busy.frame_locator("iframe").locator("iframe").evaluate("node => node.contentDocument === null")
                select = inner.locator("select")
                select.select_option(label="B")
                assert not frame.evaluate(probe)
                select.select_option(label="A")
                assert frame.evaluate(probe)
                field.click()
                frame.evaluate("""async () => {
                    window.audio = document.body.appendChild(new Audio('/silence.wav'));
                    audio.muted = true;
                    audio.loop = true;
                    await audio.play();
                }""")
                assert not frame.evaluate(probe), "muted playback in a nested document was ignored"
                frame.evaluate("audio.pause(); audio.remove()")
                assert frame.evaluate(probe)
                ctx.grant_permissions(["microphone"], origin=base)
                ctx.grant_permissions(["microphone"], origin=leaf_origin)
                start_microphone(frame)
                assert not frame.evaluate(probe), "an unattached microphone track was ignored"
                frame.evaluate("window.stream.getTracks().forEach(track => track.stop())")
                assert frame.evaluate(probe)
                frame.evaluate("""() => {
                    window.canvas = document.createElement('canvas');
                    window.feed = canvas.captureStream(1);
                    window.player = document.body.appendChild(document.createElement('video'));
                    player.srcObject = feed;
                }""")
                assert not frame.evaluate(probe), "nested media stream ignored"
                frame.evaluate("feed.getTracks().forEach(track => track.stop()); player.remove()")
                if activity == "draft":
                    field.fill("Unsent reply")
                elif activity == "microphone":
                    start_microphone(frame)
                elif activity == "playback":
                    frame.evaluate("async () => {document.body.appendChild(audio); await audio.play()}")
                elif activity == "navigation":
                    frame.evaluate("location.assign('/loading')")
                    assert server.requested.wait(5), "navigation did not reach the fixture server"
                elif activity == "sandbox":
                    frame.evaluate("""() => new Promise(resolve => {
                        const child = document.createElement('iframe');
                        child.sandbox = '';
                        child.onload = () => resolve(true);
                        child.srcdoc = '<textarea></textarea>';
                        document.body.appendChild(child);
                    })""")
                else:
                    raise ValueError(activity)
                history = chord(hwnd, ord("Y"), lambda: page_with_title(ctx, "History"))
                history.get_by_role("button", name="Archived tabs", exact=True).click()
                advance = clock.with_suffix(".tmp")
                advance.write_text(str(now + 13 * 3600))
                advance.replace(clock)
                def archived():
                    return set(db.execute("SELECT store,url FROM archived_tabs"))
                wait(lambda: (1, urls[0]) in archived(), "quiet framed tab archived")
                history.wait_for_timeout(2200)
                assert archived() == {(1, urls[0])} and not busy.is_closed()
                if activity == "draft":
                    assert field.input_value() == "Unsent reply"
                elif activity == "microphone":
                    assert frame.evaluate("stream.getAudioTracks()[0].readyState") == "live"
                elif activity == "playback":
                    assert not frame.evaluate("audio.paused")
                elif activity == "navigation":
                    server.release_response.set()
                row = history.locator("#history-archive-view .archive-row").filter(has_text=urls[0])
                row.get_by_role("button", name="Reopen").click()
                restored = wait(lambda: page_with_title(ctx, "Clean"), "framed tab restored")
                restored.frame_locator("iframe").frame_locator("iframe").locator("select").wait_for()
                assert restored.url == urls[0] and not archived()


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", 0), Documents) as server:
        server.requested = threading.Event()
        server.release_response = threading.Event()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for activity in sys.argv[2:] or ("draft", "microphone", "playback", "sandbox", "navigation"):
                run(str(Path(sys.argv[1]).resolve()), server, activity)
                print("Passed cross-origin frame activity, archive and recovery:", activity, flush=True)
        finally:
            server.release_response.set()
            server.shutdown()
