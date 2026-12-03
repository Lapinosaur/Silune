"""Check native conversion and original-byte recovery through a real WebView2 download."""

from contextlib import ExitStack
import io
import json
import os
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

from PIL import Image
from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_download_cancel import choose_destination
from verify_link_preview import wait
from verify_windows_setup import endpoint
import socket


def run(exe):
    encoded = io.BytesIO()
    Image.new("RGB", (37, 23), "#34896c").save(encoded, "PNG", compress_level=0)
    source = encoded.getvalue()
    requests = []
    release_transfer = threading.Event()

    class Site(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            self.send_response(200)
            if self.path == "/picture.png":
                requests.append(self.path)
                body = source
                self.send_header(
                    "Content-Disposition", 'attachment; filename="picture.png"'
                )
                self.send_header("Content-Type", "image/png")
            else:
                body = b"<title>Fixture</title>"
                self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if self.path == "/picture.png" and len(requests) == 4:
                self.wfile.write(body[:64])
                self.wfile.flush()
                release_transfer.wait(15)
                body = body[64:]
            try:
                self.wfile.write(body)
            except (ConnectionResetError, BrokenPipeError):
                pass

    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp,
        ThreadingHTTPServer(("127.0.0.1", 0), Site) as server,
        sync_playwright() as pw,
        ExitStack() as cleanup,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        cleanup.callback(server.shutdown)
        root = Path(temp)
        store = root / "AerisPrototype"
        store.mkdir()
        url = f"http://127.0.0.1:{server.server_port}/"
        with sqlite3.connect(store / "library.sqlite") as db:
            db.execute(
                "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
            )
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [json.dumps({"ask_download": True, "tabs": [{"url": url}]})],
            )
            db.execute(
                "CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)"
            )
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with (
            patch.dict(
                os.environ,
                WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}",
            ),
            application(str(exe), str(root)) as (proc, hwnd),
        ):
            browser = pw.chromium.connect_over_cdp(
                wait(lambda: endpoint(port), "CDP"), no_defaults=True
            )
            context = browser.contexts[0]
            events = browser.new_browser_cdp_session()

            def loaded_site():
                events.send("Browser.getVersion")
                return next((page for page in context.pages if page.url == url), None)

            site = wait(loaded_site, "fixture page")
            def downloads():
                site.wait_for_timeout(65)
                return next(
                    (
                        p
                        for p in context.pages
                        if p.title() == "Downloads" and p.url == "about:blank"
                    ),
                    None,
                )

            page = chord(hwnd, ord("J"), downloads)
            page.locator("summary").click()
            picker = page.locator("#image-format")
            picker.click()
            picker.get_by_role("option", name="Balanced", exact=True).click()
            def compression_selected():
                page.wait_for_timeout(50)
                with sqlite3.connect(store / "library.sqlite") as db:
                    return db.execute("SELECT value FROM desktop_settings WHERE key='downloads.image_compression'").fetchone() == (1,)
            wait(compression_selected, "selected compression persisted")
            site.evaluate("setTimeout(()=>location.href='/picture.png',0)")
            original = root / "picture.png"
            choose_destination(proc.pid, original)

            compressed = root / "picture - PNG.png"
            wait(lambda: compressed.is_file(), "automatic PNG compression")
            assert original.read_bytes() == source
            with Image.open(compressed) as check:
                assert compressed.stat().st_size < len(source)
                assert check.format == "PNG" and check.size == (37, 23)
            row = page.locator("article").filter(
                has=page.get_by_text(compressed.name, exact=True)
            )
            copies = root / "copies"
            copies.mkdir()
            original_button = row.get_by_role("button", name=f"Save original as… — {compressed.name}", exact=True)
            original_button.focus()
            page.keyboard.press("Enter")
            choose_destination(proc.pid, copies / original.name)
            wait(lambda: (copies / original.name).is_file(), "offline original copy")
            assert (copies / original.name).read_bytes() == source and len(
                requests
            ) == 1
            original_button.wait_for()
            assert original_button.evaluate("button => document.activeElement === button")
            row.locator("button[data-action^='redownload-']").click()
            fetched = root / "picture - original.png"
            wait(lambda: fetched.is_file(), "download original again")
            assert fetched.read_bytes() == source and len(requests) == 2
            page.get_by_text(fetched.name, exact=True).wait_for()
            assert not (root / "picture - original - PNG.png").exists()
            row.locator("button[data-action^='redownload-']").click()
            duplicate = root / "picture - original (1).png"
            wait(duplicate.is_file, "collision-safe duplicate")
            assert (
                duplicate.read_bytes() == fetched.read_bytes() == source
                and len(requests) == 3
            )
            redownload = row.get_by_role("button", name=f"Download original again — {compressed.name}", exact=True)
            redownload.focus()
            page.keyboard.press("Enter")
            try:
                cancel = row.get_by_role("button", name=f"Cancel downloading original — {compressed.name}", exact=True)
                cancel.wait_for(timeout=8000)
                assert cancel.evaluate("button => document.activeElement === button")
                page.keyboard.press("Space")
            finally:
                release_transfer.set()
            wait(lambda: row.locator("small").inner_text().startswith("Canceled"), "original transfer canceled")
            assert redownload.evaluate("button => document.activeElement === button")
            assert original.read_bytes() == source and not (root / "picture - original (2).png").exists()
            assert not list(root.glob(".silune-*"))
            print(
                json.dumps(
                    {
                        "compressed_bytes": compressed.stat().st_size,
                        "original_bytes": len(source),
                        "dimensions": [37, 23],
                        "original_bytes_identical": True,
                        "server_requests": len(requests),
                    }
                )
            )


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve())
