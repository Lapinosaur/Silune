"""Exercise pinned link routing and home restoration in disposable WebView2 profiles."""

import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_windows_setup import endpoint


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        port = self.server.server_port
        if self.path.split("?")[0] in ("/redirect", "/form-redirect"):
            self.send_response(302)
            self.send_header("Location", f"http://another.test:{port}/redirected")
            self.end_headers()
            return
        body = f"""<!doctype html><title>Pinned links</title>
        <a id="plain" href="/article">Read</a>
        <a id="stopped" href="/stopped" onclick="event.stopPropagation()">Read</a>
        <a id="spa" href="/article" onclick="event.preventDefault();history.pushState(null,'','/client-route')">Client route</a>
        <a id="fragment" href="#section">Section</a><p id="section">Text</p>
        <a id="auth" href="/v2/SIGN-IN.aspx">Sign in</a>
        <a id="identity" href="http://accounts.example.test:{port}/start">Identity provider</a>
        <a id="sibling" href="http://two.example.test:{port}/related">Same site</a>
        <a id="external" href="http://another.test:{port}/outside">External</a>
        <a id="redirect" href="/redirect">Redirect</a>
        <form action="/results"><button id="form">Find</button></form>
        <form action="/form-redirect"><button id="redirect-form">Continue</button></form>
        <iframe name="inset" src="about:blank"></iframe><a id="frame" target="inset" href="/frame">Frame</a>
        <a id="blank" target="_blank" href="/separate">New context</a>
        """
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body.encode())

    def log_message(self, *_):
        pass


def verify(exe):
    checks = {}
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()

    def url(host, path):
        return f"http://{host}:{server.server_port}{path}"

    home = url("127.0.0.1", "/home")
    try:
        for separate in (True, False):
            with (
                tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root,
                sync_playwright() as pw,
            ):
                data = Path(root) / "AerisPrototype"
                data.mkdir()
                with sqlite3.connect(data / "library.sqlite") as db:
                    db.executescript("""
                        CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                        CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                    """)
                    db.executemany(
                        "INSERT INTO workspace_settings VALUES(?,?)",
                        [
                            ("pins.linksNewTab", int(separate)),
                            ("pins.keep", int(not separate)),
                        ],
                    )
                    db.execute(
                        "INSERT INTO session VALUES(1,?)",
                        [
                            json.dumps(
                                {"active": 0, "tabs": [{"url": home, "pinned": True}]}
                            )
                        ],
                    )
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    port = sock.getsockname()[1]
                args = (
                    f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 "
                    '--no-proxy-server --host-resolver-rules="MAP *.test 127.0.0.1"'
                )
                with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args):

                    def connect():
                        ctx = pw.chromium.connect_over_cdp(
                            wait(lambda: endpoint(port), "WebView2")
                        ).contexts[0]

                        def page_at(address):
                            pages = ctx.pages
                            if pages:
                                pages[0].wait_for_timeout(30)
                            for page in ctx.pages:
                                if not page.is_closed() and page.url == address:
                                    return page
                            return None

                        pin = wait(lambda: page_at(home), "pin home")
                        return ctx, page_at, pin

                    with application(exe, root) as (app, hwnd):
                        ctx, page_at, pin = connect()

                        def ready():
                            pin.wait_for_function(
                                "(mode) => window[Symbol.for('aeris.pinLinks')]?.mode === mode",
                                arg=2 if separate else 1,
                            )

                        ready()
                        if separate:
                            for link, path in [
                                ("plain", "/article"),
                                ("stopped", "/stopped"),
                                ("blank", "/separate"),
                            ]:
                                pin.locator("#" + link).click()
                                child = wait(
                                    lambda: page_at(url("127.0.0.1", path)),
                                    "separate " + link,
                                )
                                assert pin != child and pin.url == home
                                chord(
                                    hwnd,
                                    ord("W"),
                                    lambda: child.is_closed()
                                    or page_at(url("127.0.0.1", path)) is None,
                                )
                            checks[
                                "ordinary_stopped_propagation_and_blank_links_open_separate_tabs"
                            ] = True
                            pin.locator("#redirect").click()
                            redirected = wait(
                                lambda: page_at(url("another.test", "/redirected")),
                                "redirected loose tab",
                            )
                            assert pin != redirected and pin.url == home
                            chord(
                                hwnd,
                                ord("W"),
                                lambda: redirected.is_closed()
                                or page_at(url("another.test", "/redirected")) is None,
                            )
                            checks["redirect_chain_finishes_in_the_new_tab"] = True
                            for link, destination in [
                                ("fragment", home + "#section"),
                                ("spa", url("127.0.0.1", "/client-route")),
                                ("auth", url("127.0.0.1", "/v2/SIGN-IN.aspx")),
                                ("form", url("127.0.0.1", "/results?")),
                                ("identity", url("accounts.example.test", "/start")),
                            ]:
                                pin.locator("#" + link).click()
                                pin.wait_for_url(destination)
                                assert len(ctx.pages) == 1
                                pin.goto(home)
                                ready()
                            checks[
                                "fragment_client_route_forms_and_signin_host_or_path_stay_in_pin"
                            ] = True
                            pin.locator("#frame").click()
                            frame = pin.frame(name="inset")
                            frame.wait_for_url(url("127.0.0.1", "/frame"))
                            assert pin.url == home and len(ctx.pages) == 1
                            checks["named_frame_link_stays_in_its_frame"] = True
                        else:
                            pin.goto(url("one.example.test", "/main"))
                            ready()
                            pin.locator("#sibling").click()
                            pin.wait_for_url(url("two.example.test", "/related"))
                            assert len(ctx.pages) == 1
                            ready()
                            pin.locator("#external").click()
                            overlay = wait(
                                lambda: next(
                                    iter(windows(app.pid, "AerisLinkPeek", hwnd)), None
                                ),
                                "cross-site Peek",
                            )
                            wait(
                                lambda: page_at(url("another.test", "/outside")),
                                "Peek document",
                            )
                            assert pin.url == url("two.example.test", "/related")
                            follow = url("another.test", "/script-follow")
                            pin.evaluate(
                                "address => setTimeout(() => location.assign(address), 0)",
                                follow,
                            )
                            pin.wait_for_timeout(400)
                            assert pin.url == url("two.example.test", "/related")
                            checks[
                                "recent_script_follow_to_peeked_site_preserves_pin"
                            ] = True
                            user.PostMessageW(overlay, 0x111, 2, 0)
                            wait(
                                lambda: not windows(app.pid, "AerisLinkPeek", hwnd),
                                "dismissed Peek",
                            )
                            checks[
                                "sibling_domain_stays_and_cross_site_opens_native_peek"
                            ] = True
                            chord(hwnd, ord("W"), lambda: page_at(home))
                            assert len(ctx.pages) == 1
                            checks["closing_wandered_pin_restores_home"] = True
                            pin.locator("#redirect").click()
                            wait(
                                lambda: page_at(url("another.test", "/redirected")),
                                "cross-site redirect",
                            )
                            overlay = wait(
                                lambda: next(
                                    iter(windows(app.pid, "AerisLinkPeek", hwnd)), None
                                ),
                                "redirect opens Peek",
                            )
                            assert pin.url == home
                            user.PostMessageW(overlay, 0x111, 2, 0)
                            wait(
                                lambda: not windows(app.pid, "AerisLinkPeek", hwnd),
                                "redirect Peek dismissed",
                            )
                            checks[
                                "same_site_anchor_redirect_to_other_site_opens_peek"
                            ] = True
                            pin.locator("#redirect-form").click()
                            pin.wait_for_url(url("another.test", "/redirected"))
                            assert not windows(app.pid, "AerisLinkPeek", hwnd)
                            checks[
                                "form_redirect_is_not_treated_as_a_clicked_anchor"
                            ] = True
                            pin.goto(home)
                            ready()
                            pin.wait_for_timeout(3100)
                            pin.evaluate(
                                "address => setTimeout(() => location.assign(address), 0)",
                                follow,
                            )
                            pin.wait_for_url(follow)
                            checks["a_later_script_can_navigate_the_pin"] = True
                            ready()
                    if not separate:
                        with sqlite3.connect(data / "library.sqlite") as db:
                            db.execute(
                                "UPDATE workspace_settings SET value=1 WHERE key='pins.linksNewTab'"
                            )
                        with application(exe, root) as (app, hwnd):
                            ctx, page_at, pin = connect()
                            assert len(ctx.pages) == 1 and pin.url == home
                            checks["restart_restores_pin_to_its_saved_home"] = True
                            pin.wait_for_function(
                                "window[Symbol.for('aeris.pinLinks')]?.mode === 2"
                            )
                            pin.locator("#external").click()
                            child = wait(
                                lambda: page_at(url("another.test", "/outside")),
                                "separate tab with both settings",
                            )
                            assert (
                                not windows(app.pid, "AerisLinkPeek", hwnd)
                                and pin.url == home
                            )
                            chord(
                                hwnd,
                                ord("W"),
                                lambda: child.is_closed()
                                or page_at(url("another.test", "/outside")) is None,
                            )
                            pin.locator("#identity").click()
                            wait(
                                lambda: windows(app.pid, "AerisLinkPeek", hwnd),
                                "identity provider Peek",
                            )
                            wait(
                                lambda: page_at(url("accounts.example.test", "/start")),
                                "identity provider",
                            )
                            assert pin.url == home
                            checks[
                                "new_tab_rule_precedes_peek_and_signin_uses_site_protection"
                            ] = True
    finally:
        server.shutdown()
        server.server_close()
    return checks


if __name__ == "__main__":
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
