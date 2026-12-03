"""Exercise the optional native decoder with generated WebM and isolated browser profiles."""
import argparse
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import signal
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch
from urllib.parse import urlsplit

from PIL import Image
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_profile_clearing import command


def element(tag, body):
    for count in range(1, 5):
        if len(body) < (1 << (7 * count)) - 1:
            return bytes.fromhex(tag) + ((1 << (7 * count)) | len(body)).to_bytes(count, "big") + body
    raise ValueError("Element too large")


def color_frame(color):
    img = io.BytesIO()
    Image.new("RGB", (160, 96), color).save(img, format="WEBP", quality=70)
    raw = img.getvalue()
    at = raw.index(b"VP8 ")
    return raw[at + 8 : at + 8 + int.from_bytes(raw[at + 4 : at + 8], "little")]


def movie(colors=((32, 180, 120),), *, track_encoding=b"", encode_frame=None):
    # Seekable VP8 keyframes. Different ten-second bands make previews verifiable.
    frames = [color_frame(color) for color in colors]
    header = element("1a45dfa3", element("4286", b"\1") + element("42f7", b"\1") +
                     element("42f2", b"\4") + element("42f3", b"\x08") + element("4282", b"webm") +
                     element("4287", b"\4") + element("4285", b"\2"))
    info = element("1549a966", element("2ad7b1", (1_000_000).to_bytes(3, "big")) +
                   element("4489", struct.pack(">d", 30000.)) + element("4d80", b"Silune fixture") +
                   element("5741", b"Silune fixture"))
    video = element("e0", element("b0", bytes([160])) + element("ba", bytes([96])))
    track = element("1654ae6b", element("ae", element("d7", b"\1") + element("73c5", b"\1") +
                    element("83", b"\1") + element("86", b"V_VP8") + video + track_encoding))
    clusters = bytearray()
    cues = bytearray()
    seek_head = element("114d9b74",element("4dbb",element("53ab",bytes.fromhex("1c53bb6b"))+element("53ac",b"\0"*4)))
    for t in range(0, 30000, 1000):
        frame = frames[(t // 10000) % len(frames)]
        address = len(seek_head) + len(info) + len(track) + len(clusters)
        cue_track = element("b7", element("f7",b"\1") + element("f1",address.to_bytes(4,"big")))
        cues += element("bb", element("b3",t.to_bytes(2,"big")) + cue_track)
        blocks = bytearray()
        for offset in range(0, 1000, 200):
            payload = encode_frame(frame) if encode_frame else frame
            blocks.extend(element("a3", b"\x81" + offset.to_bytes(2, "big") + b"\x80" + payload))
        clusters += element("1f43b675",element("e7",t.to_bytes(2,"big"))+blocks)
    cues_at=len(seek_head)+len(info)+len(track)+len(clusters)
    seek_head=seek_head[:-4]+cues_at.to_bytes(4,"big")
    return header + element("18538067",seek_head+info+track+clusters+element("1c53bb6b",cues))


def verify(exe, runtime):
    clip = movie()
    latest = {}
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            if self.path == "/state":
                latest.update(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
            self.send_response(204)
            self.end_headers()

        def do_GET(self):
            if urlsplit(self.path).path == "/clip.webm":
                dest = self.headers.get("Sec-Fetch-Dest")
                requests.append((dest, self.headers.get("Cookie", "")))
                if dest == "empty" and latest.get("mode") == "failure":
                    self.send_error(404)
                    return
                data = b"Invalid video bytes" if dest == "empty" and latest.get("mode")=="codec" else clip
                start=0
                if self.headers.get("Range"):
                    start=int(self.headers["Range"].split("=")[1].split("-")[0])
                    data=clip[start:]
                    self.send_response(206)
                    self.send_header("Content-Range",f"bytes {start}-{len(clip)-1}/{len(clip)}")
                else:
                    self.send_response(200)
                self.send_header("Accept-Ranges","bytes")
                self.send_header("Content-Type", "video/webm")
            else:
                mode = urlsplit(self.path).query
                self.send_response(200)
                self.send_header("Content-Type", "text/html")
                if mode == "csp":
                    self.send_header("Content-Security-Policy",
                                     f"connect-src http://127.0.0.1:{server.server_port}/state; media-src 'self'")
                self.send_header("Set-Cookie", "fixture=browser-only; SameSite=Strict")
                data = b"""<title>Video fixture</title><video width=320 height=192 muted autoplay controls></video><script>
                const v=document.querySelector('video');const mode=location.search.slice(1);
                v.volume=.55;v.onloadedmetadata=()=>v.playbackRate=1.25;
                if(mode==='blob'){fetch('/clip.webm').then(r=>r.blob()).then(b=>v.src=URL.createObjectURL(b));}
                else v.src='/clip.webm'+(mode==='signed'?'?ticket=fixture':'');
                if(mode==='captions'){v.addTextTrack('captions','Fixture','en').mode='showing';}
                setInterval(()=>fetch('/state',{method:'POST',body:JSON.stringify({mode,
                    time:v.currentTime,paused:v.paused,duration:v.duration,ready:v.readyState,
                    muted:v.muted,volume:v.volume,rate:v.playbackRate})}),100);
                </script>"""
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            try:
                self.wfile.write(data)
            except (ConnectionError, OSError):
                pass

        def log_message(self, *_):
            pass

    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    checked = {}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
            for mode in ["absent", "private", "blob", "captions", "signed", "failure", "codec", "csp", "return", "crash"]:
                requests_before = len(requests)
                latest.clear()
                directory = Path(temp) / mode
                directory.mkdir()
                selected = Path(temp) / "missing" if mode == "absent" else runtime
                url = f"http://127.0.0.1:{server.server_port}/page?{mode}"
                with patch.dict(os.environ, SILUNE_VLC_DIRECTORY=str(selected)):
                    args = ["--private"] if mode == "private" else ["--open-full",url]
                    with application(exe, str(directory), *args) as (proc, hwnd):
                        if mode == "private":
                            field=chord(hwnd,ord("L"),lambda:next(iter(windows(proc.pid,"Edit",hwnd)),None))
                            user.SendMessageW(field,0xc,0,url)
                            user.PostMessageW(field,0x100,13,1)
                        wait(lambda: latest.get("mode") == mode and latest.get("time",0)>.2, "playing "+mode)
                        def player():
                            return next(iter(windows(proc.pid, "SiluneVideoPlayer")), None)
                        command(proc.pid, hwnd, "Play in Silune")
                        if mode in ("absent", "private", "blob", "captions", "signed", "failure", "codec", "csp"):
                            mark = latest["time"]
                            wait(lambda: latest["time"]>mark+1.5, "site continues "+mode)
                            wait(lambda: not player() and not latest["paused"], "release site player after "+mode)
                            if mode == "csp":
                                assert not any(dest == "empty" for dest, _ in requests[requests_before:])
                            checked[mode + "_keeps_site_playing"] = True
                            continue
                        floating = wait(lambda: player() if latest.get("paused") else None,"VLC takes playback")
                        time.sleep(.7)
                        assert latest["paused"]
                        if mode == "return":
                            user.SendMessageW(user.GetDlgItem(floating,5),0xf5,0,0)
                            time.sleep(.6)
                            user.SendMessageW(user.GetDlgItem(floating,2),0xf5,0,0)
                            time.sleep(.4)
                            user.SendMessageW(user.GetDlgItem(floating,1),0xf5,0,0)
                            try:
                                wait(lambda: not player() and latest["time"]>13 and latest["paused"],"return seeks and pauses")
                            except AssertionError as err:
                                raise AssertionError(("return",latest.copy(),player())) from err
                            assert abs(latest["volume"]-.55)<.001 and abs(latest["rate"]-1.25)<.001
                            checked["native_seek_pause_and_return"] = True
                        else:
                            query = (f"Get-CimInstance Win32_Process -Filter 'ParentProcessId={proc.pid}' "
                                     "| Where-Object { $_.CommandLine -like '*--video-renderer*' } "
                                     "| Select-Object -ExpandProperty ProcessId")
                            ids = subprocess.check_output(["powershell","-NoProfile","-Command",query],text=True).split()
                            assert len(ids)==1
                            os.kill(int(ids[0]),signal.SIGTERM)
                            wait(lambda: not player() and not latest["paused"],"helper crash resumes site")
                            checked["decoder_crash_resumes_site"] = True
            assert any(dest=="video" and "fixture=" in cookie for dest,cookie in requests), requests
            assert any(dest=="empty" and not cookie for dest,cookie in requests), requests
            checked["credentialless_media_copy"] = True
    finally:
        server.shutdown()
        server.server_close()
    return checked


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("executable",type=Path)
    parser.add_argument("vlc_directory",type=Path)
    args=parser.parse_args()
    print(json.dumps(verify(args.executable.resolve(),args.vlc_directory.resolve()),indent=2))
