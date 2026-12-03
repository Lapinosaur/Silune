"""Save real web pages using Ctrl+Shift+B from both keyboard input paths."""

import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import threading
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import wait
from verify_windows_setup import endpoint


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<title>Shortcut fixture</title><input aria-label='Notes'>")

    def log_message(self, *_):
        pass


def verify(exe):
    with (
        ThreadingHTTPServer(("127.0.0.1", 0), Page) as server,
        ExitStack() as cleanup,
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp,
    ):
        threading.Thread(target=server.serve_forever, daemon=True).start()
        cleanup.callback(server.shutdown)
        url = f"http://127.0.0.1:{server.server_port}/article"
        folder = Path(temp) / "AerisPrototype"
        folder.mkdir()
        db_path = folder / "library.sqlite"
        with sqlite3.connect(db_path) as db:
            db.executescript("""
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [
                    json.dumps(
                        {
                            "active": 0,
                            "tabs": [{"url": "aeris://bookmarks"}, {"url": url}],
                        }
                    )
                ],
            )
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with (
            patch.dict(
                os.environ,
                WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1",
            ),
            application(exe, temp) as (_, hwnd),
            sync_playwright() as pw,
        ):
            ctx = pw.chromium.connect_over_cdp(
                wait(lambda: endpoint(port), "WebView2")
            ).contexts[0]

            def find(title):
                ctx.cookies()
                return next((p for p in ctx.pages if p.title() == title), None)

            bookmarks = wait(lambda: find("Bookmarks"), "Bookmarks page")
            badges = bookmarks.locator("button[data-silune-keys] kbd[data-held]")
            bookmarks.keyboard.down("Control")
            bookmarks.keyboard.down("Shift")
            bookmarks.keyboard.down("B")
            assert badges.all_text_contents() == ["Ctrl", "Shift", "B"]
            bookmarks.keyboard.up("B")
            bookmarks.keyboard.up("Shift")
            bookmarks.keyboard.up("Control")
            assert not badges.count()
            page = chord(hwnd, ord("2"), lambda: find("Shortcut fixture"))
            page.get_by_role("textbox").fill("keep this text")

            def saved(address):
                with sqlite3.connect(db_path) as db:
                    return db.execute(
                        "SELECT rowid FROM entries WHERE kind='aeris://bookmarks' AND url=?",
                        [address],
                    ).fetchone()

            page.keyboard.down("Control")
            page.keyboard.down("Shift")
            page.keyboard.down("B")
            first = wait(lambda: saved(url), "bookmark saved by the focused document")
            page.keyboard.down("B")
            page.keyboard.up("B")
            page.keyboard.up("Shift")
            page.keyboard.up("Control")
            assert (
                saved(url) == first
                and page.get_by_role("textbox").input_value() == "keep this text"
            )
            other = url + "-two"
            page.goto(other)

            def recorded_visit():
                with sqlite3.connect(db_path) as db:
                    return db.execute(
                        "SELECT 1 FROM entries WHERE kind='aeris://history' AND url=?",
                        [other],
                    ).fetchone()

            wait(recorded_visit, "second page finished navigating in the host")
            chord(hwnd, ord("B"), lambda: saved(other), shift=True)
            for address in (url, other):
                bookmarks.locator(f'a[href="{address}"]').wait_for(state="attached")
            chord(
                hwnd,
                ord("1"),
                lambda: bookmarks.wait_for_function(
                    "document.visibilityState === 'visible'"
                ),
            )
            assert saved(url) == first
            assert (
                bookmarks.locator(f'a[href="{url}"]')
                .inner_text()
                .startswith("Shortcut fixture")
            )
    print(
        "Verified all three badges, bookmark saving from a web input and the shell, key repeat and the existing Bookmarks tab."
    )


if __name__ == "__main__":
    verify(str(Path(sys.argv[1]).resolve()))
