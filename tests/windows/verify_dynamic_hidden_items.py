"""Pick real site elements and exercise their identities in a disposable WebView2 profile."""

import ctypes
from contextlib import contextmanager
import json
import os
from pathlib import Path
import sqlite3
import socket
import sys
import tempfile
from urllib.request import urlopen
from urllib.parse import parse_qs, urlsplit
from threading import Thread
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch
from playwright.sync_api import sync_playwright

from verify_browser_controls import application
from verify_link_preview import user, wait
from verify_windows_setup import endpoint


def start_picker(hwnd, page):
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    receiver = user.GetWindowThreadProcessId(hwnd, None)
    assert user.AttachThreadInput(caller, receiver, True)
    original = (ctypes.c_ubyte * 256)()
    try:
        assert user.GetKeyboardState(original)
        pressed = (ctypes.c_ubyte * 256).from_buffer_copy(original)
        for key in (0x10, 0xA0, 0x11, 0xA2):
            pressed[key] = 0x80
        assert user.SetKeyboardState(pressed)
        assert user.PostMessageW(hwnd, 0x100, ord("H"), 1)
        page.wait_for_function(
            "typeof document[Symbol.for('aeris.elementPicker')] === 'function'",
            timeout=8000,
        )
    finally:
        user.SetKeyboardState(original)
        user.AttachThreadInput(caller, receiver, False)


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        route = urlsplit(self.path)
        if route.path == "/observed":
            self.server.observed = parse_qs(route.query)["mint"][0]
            self.send_response(204)
            self.end_headers()
            return
        self.server.served = True
        body = b"""<!doctype html><meta charset=utf-8><title>Card fixture</title>
        <style>article { display:inline-block; padding:12px; margin:3px; width:96px; height:70px; }
        h3 { margin:0 } section { min-height:10px;padding:6px }</style>
        <main></main><script>
        const app = document.querySelector('main');
        function render(items) {
            app.replaceChildren();
            for (const [name, group, id] of items) {
                const card = document.createElement('article');
                card.className = group; if (id) card.dataset.productId = id;
                const h = document.createElement('h3'); h.textContent = name;
                const price=document.createElement('span'); price.textContent = '12.00';
                card.append(h,price); app.append(card);
            }
        }
        setTimeout(()=>render([
          ['Mint 250g','card'],['Mint 500g','card'],['Coffee','offer promo'],
          ['Bread','offer promo'],['Plums','card','sku-5']]),70);
        if (location.search==='?monitor') {
            let previous;
            setInterval(()=>{
                const card=[...document.querySelectorAll('article')].find(el=>el.querySelector('h3').textContent==='Mint 500g');
                if (!card) return;
                const state=getComputedStyle(card).display==='none'?'hidden':'visible';
                if (previous!==state) {previous=state;fetch('/observed?mint='+state);}
            },100);
        }
        </script>"""
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def verify(exe):
    server = ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    server.served = False
    server.observed = None
    Thread(target=server.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{server.server_port}/cards"
    checks = {}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
            data = Path(temp) / "AerisPrototype"
            data.mkdir()
            database = data / "library.sqlite"
            with sqlite3.connect(database) as db:
                db.executescript("""
                    CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    INSERT INTO desktop_settings VALUES ('welcome_complete',1),('updates.automatic',0);
                """)
            db.close()

            @contextmanager
            def app(suffix=""):
                server.served = False
                target = url + suffix
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    port = sock.getsockname()[1]
                with (
                    patch.dict(
                        os.environ,
                        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-address=127.0.0.1 --remote-debugging-port={port}",
                    ),
                    application(exe, temp, "--open-full", target) as (_, hwnd),
                    sync_playwright() as play,
                ):
                    wait(lambda: server.served, "loopback navigation")

                    def loaded():
                        try:
                            with urlopen(
                                f"http://127.0.0.1:{port}/json/list", timeout=1
                            ) as result:
                                return any(
                                    item.get("url") == target
                                    for item in json.load(result)
                                )
                        except OSError:
                            return False

                    wait(loaded, "loaded card target")
                    ctx = play.chromium.connect_over_cdp(
                        wait(lambda: endpoint(port), "WebView2"), no_defaults=True
                    ).contexts[0]
                    page = wait(
                        lambda: next(
                            (
                                p
                                for p in reversed(ctx.pages)
                                if p.title() == "Card fixture" and p.url == target
                            ),
                            None,
                        ),
                        "card document",
                    )
                    page.locator("article").first.wait_for(state="attached")
                    yield hwnd, page

            def hidden(page, names):
                read = """() => [...document.querySelectorAll('article')].filter(el => getComputedStyle(el).display==='none')
                      .map(el=>el.querySelector('h3').textContent)"""
                try:
                    page.wait_for_function(
                        "wanted => JSON.stringify(("
                        + read
                        + ")()) === JSON.stringify(wanted)",
                        arg=names,
                        timeout=9000,
                    )
                except Exception as exc:
                    raise AssertionError(
                        f"Expected hidden {names}, observed {page.evaluate(read)} on {page.url}"
                    ) from exc

            def pick(hwnd, page, label, *, alt=False, parent=False):
                start_picker(hwnd, page)
                heading = page.get_by_role("heading", name=label, exact=True)
                card = heading.locator("..")
                rect = (heading if parent else card).bounding_box()
                x, y = (rect["x"] + 3, rect["y"] + 3)
                page.mouse.move(x, y)
                if parent:
                    page.keyboard.press("ArrowUp")
                    page.keyboard.press("ArrowDown")
                    page.keyboard.press("ArrowUp")
                if alt:
                    page.keyboard.down("Alt")
                    assert page.get_by_text(
                        "Hide all 2 similar items", exact=False
                    ).is_visible()
                try:
                    page.mouse.click(x, y)
                finally:
                    if alt:
                        page.keyboard.up("Alt")

            with app() as (hwnd, page):
                start_picker(hwnd, page)
                page.get_by_role("heading", name="Mint 250g").evaluate("e=>e.click()")
                page.keyboard.press("Escape")
                hidden(page, [])
                with sqlite3.connect(database) as db:
                    assert db.execute(
                        "SELECT (SELECT count(*) FROM hidden_items) + (SELECT count(*) FROM hidden_content)"
                    ).fetchone() == (0,)
                db.close()
                with application(exe, temp, "--open-full", url + "?monitor"):
                    wait(
                        lambda: server.observed == "visible", "same-site window started"
                    )
                    pick(hwnd, page, "Mint 500g", parent=True)
                    hidden(page, ["Mint 500g"])
                    wait(
                        lambda: server.observed == "hidden",
                        "live propagation to another window",
                    )
                checks["live_pick_reaches_another_open_window"] = True
                checks["trusted_pick_parent_child_and_escape"] = True
                page.evaluate(
                    "render([['Cart entry','card'],['Mint 250g','card'],['Mint 500g','card']])"
                )
                hidden(page, ["Mint 500g"])
                page.evaluate(
                    "document.querySelectorAll('h3')[2].firstChild.data = 'Mint 550g'"
                )
                hidden(page, [])
                page.evaluate(
                    "document.querySelectorAll('h3')[0].textContent = 'Mint 500g'"
                )
                hidden(page, ["Mint 500g"])
                page.evaluate(
                    "document.querySelector('main').append(document.querySelector('article').cloneNode(true))"
                )
                hidden(page, [])
                page.evaluate("document.querySelector('article:last-child').remove()")
                hidden(page, ["Mint 500g"])
                checks["reordered_replaced_near_match_absent_and_ambiguous"] = True
                page.reload()
                page.locator("article").first.wait_for(state="attached")
                hidden(page, ["Mint 500g"])
                pick(hwnd, page, "Plums")
                hidden(page, ["Mint 500g", "Plums"])
                pick(hwnd, page, "Coffee", alt=True)
                hidden(page, ["Mint 500g", "Coffee", "Bread", "Plums"])
                with sqlite3.connect(database) as db:
                    selectors = [
                        r[0]
                        for r in db.execute(
                            "SELECT selector FROM hidden_items WHERE host='127.0.0.1' ORDER BY selector"
                        )
                    ]
                    identities = list(
                        db.execute(
                            "SELECT family,identity FROM hidden_content WHERE host='127.0.0.1'"
                        )
                    )
                    assert identities == [("article.card", "heading:Mint 500g")], (
                        identities
                    )
                    assert selectors == [
                        "article.offer.promo",
                        'article[data-product-id="sku-5"]',
                    ], selectors
                db.close()
                checks["one_persisted_rule_per_pick_and_alt_match_count"] = True
            with app("?restart") as (_, page):
                page.wait_for_load_state("networkidle")
                hidden(page, ["Mint 500g", "Coffee", "Bread", "Plums"])
                page.evaluate(
                    "render([['New offer','offer promo'],['Renamed plums','card','sku-5'],['Mint 250g','card'],['New mint','card']])"
                )
                hidden(page, ["New offer", "Renamed plums"])
                page.evaluate(
                    "document.querySelector('article:last-child h3').textContent='Mint 500g'"
                )
                hidden(page, ["New offer", "Renamed plums", "Mint 500g"])
                with sqlite3.connect(database) as db:
                    db.execute("DELETE FROM hidden_content")
                db.close()
                hidden(page, ["New offer", "Renamed plums"])
                checks[
                    "restart_late_insert_product_identity_new_promos_and_live_removal"
                ] = True
    finally:
        server.shutdown()
        server.server_close()
    return checks


if __name__ == "__main__":
    print(json.dumps(verify(Path(sys.argv[1]).resolve()), indent=2))
