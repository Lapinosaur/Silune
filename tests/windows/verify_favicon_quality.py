"""Check site artwork at History and tab densities in a disposable Windows profile."""

import argparse
import base64
from contextlib import contextmanager
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
import json
import math
import os
from pathlib import Path
import socket
import sqlite3
import tempfile
import threading
from unittest.mock import patch

from PIL import Image, ImageDraw
from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_first_run_defaults import appearance
from verify_link_preview import wait
from verify_profile_clearing import command


def artwork(size, ink):
    factor = 4
    image = Image.new("RGBA", (size * factor, size * factor))
    draw = ImageDraw.Draw(image)
    n = image.width
    for i in range(12):
        a = math.pi * i / 6
        radius = n * (0.44 if i % 2 else 0.48)
        draw.line(
            (n / 2, n / 2, n / 2 + math.cos(a) * radius, n / 2 + math.sin(a) * radius),
            fill=ink,
            width=max(2, round(n * 0.058)),
        )
    image = image.resize((size, size), Image.Resampling.LANCZOS)
    out = BytesIO()
    image.save(out, format="PNG")
    return out.getvalue()


@contextmanager
def site():
    files = {
        "small.png": artwork(16, "#c38265"),
        "light.png": artwork(96, "#a74e32"),
        "dark.png": artwork(96, "#fcaa80"),
    }
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            name = self.path.lstrip("/")
            requests.append(
                (name, self.headers.get("Cookie"), self.headers.get("Referer"))
            )
            if name in files:
                body, mime = files[name], "image/png"
            elif name == "shape.svg":
                mime = "image/svg+xml"
                body = b'<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><circle cx="8" cy="8" r="7" fill="#30566a"/></svg>'
            elif name == "vector":
                mime = "text/html"
                body = b'<title>Vector fixture</title><link rel="icon" sizes="any" type="image/svg+xml" href="/shape.svg"><link rel="icon" sizes="16x16" href="/small.png">'
            else:
                tags = "".join(
                    f'<link rel="icon" sizes="96x96" media="(prefers-color-scheme: {t})" href="/{t}.png">'
                    for t in ("dark", "light")
                )
                outside = f'<link rel="apple-touch-icon" sizes="192x192" href="http://localhost:{self.server.server_port}/outside.png">'
                body = (
                    "<title>Artwork fixture</title>"
                    + outside
                    + tags
                    + '<link rel="icon" sizes="16x16" href="/small.png">'
                ).encode()
                mime = "text/html"
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "max-age=600")
            self.end_headers()
            self.wfile.write(body)

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield f"http://127.0.0.1:{server.server_port}", files, requests
        finally:
            server.shutdown()


def verify(exe, evidence, pictures):
    shots = {}
    with (
        site() as (origin, files, requests),
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp,
    ):
        data = Path(temp) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite", isolation_level=None) as db:
            db.executescript("""
                CREATE TABLE entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url));
                CREATE TABLE tab_icons(store INTEGER NOT NULL,origin TEXT NOT NULL,path TEXT NOT NULL,
                     dark INTEGER NOT NULL,fingerprint BLOB NOT NULL,icon BLOB NOT NULL,PRIMARY KEY(store,origin,path,dark));
            """)
            old = "https://silune-legacy.example"
            db.execute(
                "INSERT INTO entries VALUES('aeris://history',?,'Legacy artwork')",
                [old + "/saved"],
            )
            for theme in [0, 1]:
                db.execute(
                    "INSERT INTO tab_icons VALUES(1,?,'/saved',?,?,?)",
                    (
                        old,
                        theme,
                        sha256(files["small.png"]).digest(),
                        files["small.png"],
                    ),
                )
            db.execute(
                "INSERT INTO tab_icons VALUES(1,?,'/reader',1,?,?)",
                (origin, sha256(files["small.png"]).digest(), files["small.png"]),
            )
            with socket.socket() as channel:
                channel.bind(("127.0.0.1", 0))
                port = channel.getsockname()[1]
            with (
                patch.dict(
                    os.environ,
                    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}",
                ),
                application(str(exe), temp, "--open-full", origin + "/reader") as (
                    proc,
                    hwnd,
                ),
                sync_playwright() as pw,
            ):

                def connect():
                    try:
                        return pw.chromium.connect_over_cdp(
                            f"http://127.0.0.1:{port}", timeout=500, no_defaults=True
                        )
                    except Exception:
                        return None

                ctx = wait(connect, "CDP on the temporary test profile").contexts[0]
                page = ctx.pages[0]
                page.wait_for_url(origin + "/reader")

                def cached(dark):
                    row = db.execute(
                        "SELECT t.icon,d.icon FROM tab_icons t JOIN tab_icon_details d ON d.parent=t.rowid WHERE t.origin=? AND t.path='/reader' AND t.dark=?",
                        (origin, dark),
                    ).fetchone()
                    if not row:
                        return None
                    return [Image.open(BytesIO(raw)) for raw in row]

                def scene(theme):
                    appearance(proc, hwnd, theme)
                    wait(
                        lambda: page.evaluate(
                            'matchMedia("(prefers-color-scheme: dark)").matches'
                        )
                        == (theme == "Dark"),
                        theme + " page media",
                    )
                    try:
                        compact, detail = wait(
                            lambda: cached(theme == "Dark"), theme + " detail recorded"
                        )
                    except AssertionError:
                        print(
                            "sources:",
                            [
                                (
                                    row[0],
                                    row[1],
                                    row[2],
                                    Image.open(BytesIO(row[3])).size,
                                )
                                for row in db.execute(
                                    "select origin,path,dark,icon from tab_icons"
                                )
                            ],
                            requests,
                            flush=True,
                        )
                        raise
                    assert compact.width < detail.width and detail.width == 96, (
                        compact.size,
                        detail.size,
                    )
                    rgb = detail.convert("RGBA").getpixel((48, 48))
                    assert (
                        sum(
                            abs(a - b)
                            for a, b in zip(
                                rgb,
                                Image.open(
                                    BytesIO(files[theme.lower() + ".png"])
                                ).getpixel((48, 48)),
                            )
                        )
                        < 5
                    ), (theme, rgb)
                    return compact.width

                base = scene("Light")
                scene("Dark")
                before = len(requests)
                command(proc.pid, hwnd, "History")

                def active():
                    page.wait_for_timeout(50)
                    return next((p for p in ctx.pages if p.title() == "History"), None)

                history = wait(active, "History")
                detail = (
                    history.locator(".history-row")
                    .filter(has_text="Artwork fixture")
                    .locator(".history-icon img")
                )
                legacy = (
                    history.locator(".history-row")
                    .filter(has_text="Legacy artwork")
                    .locator(".history-icon img")
                )
                wait(
                    lambda: detail.count()
                    and detail.evaluate("n=>n.complete && n.naturalWidth===96"),
                    "History chooses detail",
                )
                assert legacy.evaluate(
                    "n=>n.complete && n.naturalWidth===16 && n.getBoundingClientRect().width===16"
                )
                assert detail.evaluate(
                    "n=>n.getBoundingClientRect().width===24 && n.src.startsWith('data:image/png;base64,')"
                )
                session = ctx.new_cdp_session(history)
                for theme in ["Light", "Dark"]:
                    appearance(proc, hwnd, theme)
                    wait(
                        lambda: history.evaluate(
                            "getComputedStyle(document.documentElement).colorScheme"
                        )
                        == theme.lower(),
                        theme + " History",
                    )
                    expected = Image.open(
                        BytesIO(files[theme.lower() + ".png"])
                    ).getpixel((48, 48))

                    def ink():
                        return detail.evaluate("""n=>{if(!n.complete||!n.naturalWidth)return [];const c=document.createElement('canvas');c.width=c.height=96;
                          const x=c.getContext('2d');x.drawImage(n,0,0);return [...x.getImageData(48,48,1,1).data]}""")

                    wait(
                        lambda: tuple(ink()) == expected,
                        theme + " History uses theme artwork",
                    )
                    for density in (1, 2):
                        session.send(
                            "Emulation.setDeviceMetricsOverride",
                            {
                                "width": 870,
                                "height": 580,
                                "deviceScaleFactor": density,
                                "mobile": False,
                            },
                        )
                        icon = detail.locator("..")
                        assert history.evaluate("devicePixelRatio") == density
                        bounds = icon.bounding_box()
                        capture = session.send(
                            "Page.captureScreenshot",
                            {
                                "format": "png",
                                "fromSurface": True,
                                "clip": dict(bounds, scale=1),
                            },
                        )
                        image = Image.open(
                            BytesIO(base64.b64decode(capture["data"]))
                        ).convert("RGB")
                        # CSS grid centering can put the first row on a half CSS pixel.
                        assert all(
                            abs(axis - 30 * density) <= density for axis in image.size
                        ), (theme, density, image.size)
                        shots[(theme, density)] = image
                assert len(requests) == before, (before, requests)
                assert not any(name == "outside.png" for name, _, _ in requests)
                assert db.execute(
                    "SELECT COUNT(*) FROM tab_icon_details d JOIN tab_icons t ON t.rowid=d.parent WHERE t.origin=?",
                    (origin,),
                ).fetchone() == (2,)
                page.goto(origin + "/vector")

                def stored_vector():
                    row = db.execute(
                        "SELECT d.icon FROM tab_icon_details d JOIN tab_icons t ON d.parent=t.rowid WHERE t.origin=? AND t.path='/vector'",
                        [origin],
                    ).fetchone()
                    return Image.open(BytesIO(row[0])).convert("RGBA") if row else None

                vector = wait(stored_vector, "scalable artwork in the profile cache")
                assert vector.size == (96, 96) and vector.getpixel((48, 48)) == (
                    48,
                    86,
                    106,
                    255,
                )
                with db:
                    db.execute("DELETE FROM tab_icons WHERE origin=?", [origin])
                    assert db.execute(
                        "SELECT COUNT(*) FROM tab_icon_details"
                    ).fetchone() == (0,)
                evidence.update(
                    native_compact_pixels=base,
                    history_source_pixels=96,
                    history_display_css_pixels=24,
                    legacy_source_and_display_css_pixels=16,
                    appearance_variants=["light", "dark"],
                    captured_device_pixel_ratios=[1, 2],
                    history_network_requests=0,
                    existing_entry_upgraded_on_revisit=True,
                    foreign_touch_icon_requests=0,
                    vector_with_16px_viewport_rasterized_at=96,
                    removed_base_icons_remove_cached_renditions=True,
                )
    if pictures:
        from PIL import ImageFont

        sheet = Image.new("RGB", (376, 203), "#222524")
        draw = ImageDraw.Draw(sheet)
        font = ImageFont.truetype("segoeui.ttf", 16)
        for col, theme in enumerate(["Light", "Dark"]):
            x = 10 + col * 183
            draw.text((x, 9), theme, fill="white", font=font)
            for row, density in enumerate((1, 2)):
                y = 44 + row * 82
                shot = shots[(theme, density)]
                sheet.paste(shot, (x, y))
                draw.text(
                    (x + 72, y + 6), f"{density}× pixels", fill="#d5dfda", font=font
                )
        pictures.parent.mkdir(parents=True, exist_ok=True)
        sheet.save(pictures)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--picture", type=Path)
    args = parser.parse_args()
    evidence = {}
    verify(args.executable.resolve(), evidence, args.picture)
    print(
        json.dumps(
            {
                "executable_sha256": sha256(args.executable.read_bytes()).hexdigest(),
                "checks": evidence,
            },
            indent=2,
        )
    )
