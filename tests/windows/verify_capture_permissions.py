"""Test persistent origin permissions with Chromium's synthetic camera and microphone."""

from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import ctypes
from ctypes import wintypes
import json
import os
import socket
import sqlite3
import sys
import tempfile
import threading
from urllib.request import urlopen

from playwright.sync_api import sync_playwright
from verify_address_line import value
from verify_browser_controls import application
from verify_download_folder import click
from verify_profile_clearing import menu
from verify_link_preview import user, wait


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<!doctype html><title>Capture permission fixture</title>")

    def log_message(self, *_):
        pass


@contextmanager
def origin():
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/"
        finally:
            server.shutdown()


def verify(executable, observe=None):
    checks = {}
    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root,
        origin() as site,
        origin() as other,
    ):
        data = Path(root) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.execute(
                "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
            )
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [json.dumps({"active": 0, "tabs": [{"url": site}]})],
            )
        db.close()
        previous = os.environ.get("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
        try:
            for restart in (False, True):
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    port = sock.getsockname()[1]
                os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
                    f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 "
                    "--enable-automation --use-fake-device-for-media-stream"
                )

                def endpoint():
                    try:
                        with urlopen(
                            f"http://127.0.0.1:{port}/json/version", timeout=1
                        ) as r:
                            return json.load(r)["webSocketDebuggerUrl"]
                    except OSError:
                        return None

                with (
                    application(executable, root) as (app, hwnd),
                    sync_playwright() as pw,
                ):
                    browser = pw.chromium.connect_over_cdp(
                        wait(endpoint, "WebView2 inspector")
                    )
                    args = browser.new_browser_cdp_session().send(
                        "Browser.getBrowserCommandLine"
                    )["arguments"]
                    assert "--use-fake-device-for-media-stream" in args, (
                        "Synthetic devices were not enabled."
                    )
                    assert not any(
                        "use-fake-ui-for-media-stream" in arg for arg in args
                    )
                    page = wait(
                        lambda: next(
                            (
                                p
                                for c in browser.contexts
                                for p in c.pages
                                if p.title() == "Capture permission fixture"
                            ),
                            None,
                        ),
                        "origin page",
                    )
                    query = "async name => (await navigator.permissions.query({name})).state"

                    def choose(name, label, expected):
                        rect = wintypes.RECT()
                        user.GetClientRect(hwnd, ctypes.byref(rect))
                        footer = rect.bottom * 96 / user.GetDpiForWindow(hwnd) - 20
                        field = user.GetDlgItem(hwnd, 380)
                        click(hwnd, 21, footer)
                        wait(lambda: user.IsWindowVisible(field), "Settings opened")
                        user.SendMessageW(field, 0x0C, 0, "Site permissions")
                        user.PostMessageW(field, 0x100, 13, 1)
                        wait(lambda: value(field) == "", "permission editor selected")
                        user.PostMessageW(hwnd, 0x100, 0x20, 1)
                        menu(app.pid, hwnd, name.title())
                        if name == "camera" and label == "Block":
                            assert page.evaluate(
                                "stream.getTracks().every(t=>t.readyState==='live') && audioStream.getAudioTracks()[0].readyState==='live'"
                            )
                        menu(app.pid, hwnd, label)
                        wait(
                            lambda: page.evaluate(query, name) == expected,
                            f"{name} {expected}",
                        )
                        click(hwnd, 21, footer)
                        wait(lambda: not user.IsWindowVisible(field), "Settings closed")

                    if not restart:
                        for name in ("camera", "microphone"):
                            assert page.evaluate(query, name) == "prompt"
                            choose(name, "Allow", "granted")
                        continue
                    assert all(
                        page.evaluate(query, name) == "granted"
                        for name in ("camera", "microphone")
                    )
                    checks["allow_survives_browser_restart"] = True
                    page.goto(other)
                    assert all(
                        page.evaluate(query, name) == "prompt"
                        for name in ("camera", "microphone")
                    )
                    checks["distinct_loopback_port_has_independent_choices"] = True
                    page.goto(site)
                    labels = page.evaluate("""async () => {
                        const devices = await navigator.mediaDevices.enumerateDevices();
                        const fake = kind => devices.find(d=>d.kind===kind && /fake/i.test(d.label));
                        const video = fake('videoinput'), audio = fake('audioinput');
                        if (!video || !audio) throw Error('Synthetic capture devices are required.');
                        window.stream = await navigator.mediaDevices.getUserMedia({
                            video:{deviceId:{exact:video.deviceId}},audio:{deviceId:{exact:audio.deviceId}}});
                        window.audioStream = await navigator.mediaDevices.getUserMedia({audio:{deviceId:{exact:audio.deviceId}}});
                        return stream.getTracks().map(t=>[t.kind,t.label,t.readyState]);
                    }""")
                    assert page.evaluate("""() => !document.querySelector("audio,video")
                        && window[Symbol.for("silune.captureInUse")]()""")
                    checks["detached_capture_tracks_prevent_sleep"] = True
                    assert sorted(t[0] for t in labels) == ["audio", "video"] and all(
                        "fake" in t[1].lower() and t[2] == "live" for t in labels
                    )
                    checks["combined_request_opens_two_live_synthetic_tracks"] = True
                    for name, kind in [("camera", "video"), ("microphone", "audio")]:
                        choose(name, "Block", "denied")
                        page.wait_for_function(
                            "kind=>stream.getTracks().find(t=>t.kind===kind).readyState==='ended'",
                            arg=kind,
                            timeout=7000,
                        )
                        if name == "camera":
                            assert page.evaluate(query, "microphone") == "granted"
                            remaining = page.evaluate(
                                "({combined_microphone:stream.getAudioTracks()[0].readyState,separate_microphone:audioStream.getAudioTracks()[0].readyState})"
                            )
                            if observe:
                                observe(remaining)
                            page.evaluate("""async () => {
                                const devices=await navigator.mediaDevices.enumerateDevices();
                                const audio=devices.find(d=>d.kind==='audioinput' && /fake/i.test(d.label));
                                if (!audio) throw Error('Synthetic microphone is required.');
                                window.audioStream=await navigator.mediaDevices.getUserMedia({audio:{deviceId:{exact:audio.deviceId}}});
                            }""")
                            assert (
                                page.evaluate(
                                    "audioStream.getAudioTracks()[0].readyState"
                                )
                                == "live"
                            )
                            checks[
                                "camera_denial_preserves_microphone_grant_and_allows_fresh_audio_capture"
                            ] = True
                        error = page.evaluate(
                            """async kind => {
                            try { const s=await navigator.mediaDevices.getUserMedia({[kind]:true}); s.getTracks().forEach(t=>t.stop()); return null }
                            catch(e){return e.name}
                        }""",
                            kind,
                        )
                        assert error == "NotAllowedError", (name, error)
                        checks[
                            f"blocking_{name}_ends_active_track_and_refuses_new_capture"
                        ] = True
                        if name == "microphone":
                            page.wait_for_function(
                                "audioStream.getAudioTracks()[0].readyState==='ended'"
                            )
                    page.wait_for_function('!window[Symbol.for("silune.captureInUse")]()')
                    checks["ended_capture_releases_sleep_guard"] = True
                    for name in ("camera", "microphone"):
                        choose(name, "Ask", "prompt")
                    page.reload()
                    assert all(
                        page.evaluate(query, name) == "prompt"
                        for name in ("camera", "microphone")
                    )
                    checks["ask_clears_both_saved_choices_after_reload"] = True
        finally:
            if previous is None:
                os.environ.pop("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", None)
            else:
                os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = previous
    return checks


if __name__ == "__main__":
    microphone_tracks = {}
    checks = verify(str(Path(sys.argv[1]).resolve()), microphone_tracks.update)
    print(
        json.dumps(
            {
                "checks": checks,
                "microphone_tracks_after_camera_block": microphone_tracks,
            },
            indent=2,
        )
    )
