"""Measure the reading indicator in a real tab row using only a disposable fixture window."""

import argparse
import hashlib
import io
import json
import os
import socket
import sqlite3
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest.mock import patch

import numpy as np
from PIL import Image, ImageDraw
from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import wait, user
from verify_tab_icons import captured, pink
from verify_windows_setup import endpoint


class Article(BaseHTTPRequestHandler):
    def do_GET(self):
        content_type = "text/html"
        if self.path == "/icon.png":
            content_type = "image/png"
            icon = Image.new("RGBA", (32, 32))
            draw = ImageDraw.Draw(icon)
            draw.rounded_rectangle((0, 0, 31, 31), radius=7, fill="#CC36A7")
            draw.polygon([(10, 6), (22, 6), (22, 25), (16, 21), (10, 25)], fill="white")
            png = io.BytesIO()
            icon.save(png, format="PNG")
            body = png.getvalue()
        else:
            body = b"""<!doctype html><title>Field Notes</title><link rel=icon href=/icon.png>
            <style>*{margin:0}article{height:4000px}</style><article>Reading fixture</article>"""
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def verify(exe, picture, dark):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Article)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        with (
            tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root,
            sync_playwright() as pw,
        ):
            store = Path(root) / "AerisPrototype"
            store.mkdir()
            url = f"http://127.0.0.1:{server.server_port}/"
            with sqlite3.connect(store / "library.sqlite") as db:
                db.executescript("""
                    CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                    CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO desktop_settings VALUES('welcome_complete',1);
                    CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO visual_preferences VALUES('look.system',0),('look.manualDark',1),('motion.instant',1);
                """)
                db.execute(
                    "UPDATE visual_preferences SET value=? WHERE key='look.manualDark'",
                    (int(dark),),
                )
                state = dict(
                    active=0,
                    dark=dark,
                    side_width=190,
                    tabs=[
                        dict(
                            url=url + n,
                            title=("Field Notes" if n == "A" else "Archive"),
                            named=True,
                        )
                        for n in ("A", "B")
                    ],
                )
                db.execute("INSERT INTO session VALUES(1,?)", [json.dumps(state)])
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            args = (
                f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
            )
            with (
                patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args),
                application(exe, root) as (_, hwnd),
            ):
                ctx = pw.chromium.connect_over_cdp(
                    wait(lambda: endpoint(port), "local runtime")
                ).contexts[0]

                def article():
                    for candidate in ctx.pages:
                        candidate.wait_for_timeout(30)
                        if candidate.url == url + "A":
                            return candidate
                    ctx.cookies()
                    return None

                page = wait(article, "fixture tab")
                page.wait_for_load_state()
                scale = user.GetDpiForWindow(hwnd) / 96
                base = captured(hwnd, False, lambda frame: pink(frame).sum() > 35)
                y = int(np.min(np.where(pink(base))[0]) + 6 * scale)
                # Under the icon and text, sample the interior of this rounded row.
                y += round(9 * scale)
                samples = [round(x * scale) for x in (34, 73, 117)]

                def values(frame):
                    return frame[y, samples].astype(float).mean(axis=1)

                ground = values(base)
                cases = {}

                def observe(name, bits):
                    def visible(frame):
                        diff = (values(frame) - ground) * (1 if dark else -1)
                        return np.all(np.where(bits, diff > 7, np.abs(diff) < 5))

                    seen = captured(hwnd, False, visible)
                    cases[name] = [round(v, 1) for v in (values(seen) - ground)]
                    return seen

                def scroll(fraction):
                    page.evaluate(
                        "f => scrollTo({top:(document.scrollingElement.scrollHeight-innerHeight)*f,behavior:'instant'})",
                        fraction,
                    )

                scroll(0.50)
                mid = observe("halfway", [True, True, False])
                if picture:
                    Image.fromarray(
                        mid[
                            max(0, y - round(24 * scale)) : y + round(7 * scale),
                            : round(184 * scale),
                            ::-1,
                        ]
                    ).save(picture)
                scroll(1)
                observe("bottom", [True, True, True])
                scroll(0.25)
                observe("back_up", [True, False, False])
                page.evaluate(
                    "document.querySelector('article').style.height='18000px'"
                )
                observe("article_grew", [False, False, False])
                scroll(0.50)
                observe("before_switch", [True, True, False])
                chord(hwnd, ord("2"), lambda: time.sleep(0.15) or True)
                chord(hwnd, ord("1"), lambda: time.sleep(0.15) or True)
                observe("return_to_tab", [True, True, False])
                page.goto(url + "fresh")
                observe("new_navigation", [False, False, False])
                page.evaluate(
                    "document.body.innerHTML='<main style=\"height:100vh;overflow:auto\"><article></article></main>';document.querySelector('main').scrollTop=20000"
                )
                observe("full_page_scroll_container", [True, True, True])
                page.evaluate("document.body.innerHTML='<p>Short page</p>'")
                observe("short_page", [False, False, False])
                assert page.evaluate("typeof siluneReadingPosition") == "undefined"
                return {
                    "executable_sha256": hashlib.sha256(
                        Path(exe).read_bytes()
                    ).hexdigest(),
                    "tab_row_sample_deltas": cases,
                    "binding_isolated_from_website": True,
                }
    finally:
        server.shutdown()
        server.server_close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("exe")
    parser.add_argument("--picture")
    parsed = parser.parse_args()
    dark = verify(parsed.exe, parsed.picture, True)
    light = verify(parsed.exe, None, False)
    assert light["executable_sha256"] == dark["executable_sha256"]
    print(
        json.dumps(
            {
                "executable_sha256": dark["executable_sha256"],
                "dark": dark["tab_row_sample_deltas"],
                "light": light["tab_row_sample_deltas"],
                "binding_isolated_from_website": True,
            },
            indent=2,
        )
    )
