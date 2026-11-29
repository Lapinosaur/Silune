"""Exercise Shield through WebView2 using a local TLS server for every test host."""
import base64
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.request import urlopen

from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import user, wait
from verify_profile_clearing import menu
from verify_update_transport import tls_context


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/frame"):
            self.server.frames.add(self.path)
        if self.path == "/" or self.path.startswith("/frame"):
            data = b"<title>Shield fixture</title><div class='ad-slot'>Generic slot</div><div class='ad'>Site slot</div><shreddit-ad-post>Promoted</shreddit-ad-post><div id='regular'>Article</div>"
            content_type = "text/html"
        else:
            data = b"delivered"
            content_type = "text/plain"
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *_):
        pass


def spki(root):
    openssl = shutil.which("openssl") or Path(os.environ["ProgramFiles"]) / "Git/usr/bin/openssl.exe"
    public = subprocess.check_output([openssl, "x509", "-in", root / "server.pem", "-pubkey", "-noout"])
    key = subprocess.check_output([openssl, "pkey", "-pubin", "-outform", "DER"], input=public)
    return base64.b64encode(hashlib.sha256(key).digest()).decode()


def run(exe):
    domains = (Path(__file__).resolve().parents[2] / "src/shield-domains.txt").read_text().splitlines()
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        server.frames = set()
        ctx, _ = tls_context(root)
        server.socket = ctx.wrap_socket(server.socket, server_side=True)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            debug_port = sock.getsockname()[1]
        previous = os.environ.get("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
        os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
            f'--no-proxy-server --host-resolver-rules="MAP * 127.0.0.1" '
            f'--ignore-certificate-errors-spki-list={spki(root)} '
            f'--remote-debugging-port={debug_port} --remote-debugging-address=127.0.0.1'
        )

        def endpoint():
            try:
                with urlopen(f"http://127.0.0.1:{debug_port}/json/version", timeout=1) as res:
                    return json.load(res)["webSocketDebuggerUrl"]
            except OSError:
                return None

        def url(host, path="/"):
            return f"https://{host}:{server.server_port}{path}"

        try:
            for enabled in (True, False):
                profile = root / str(enabled)
                dbdir = profile / "AerisPrototype"
                dbdir.mkdir(parents=True)
                with sqlite3.connect(dbdir / "library.sqlite") as db:
                    db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
                    db.execute("INSERT INTO session VALUES (1,?)", [json.dumps({"shield": enabled, "active": 0, "tabs": [{"url": "aeris://scroll"}]})])
                    db.execute("CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                    db.execute("INSERT INTO browser_options VALUES ('tracking',0)")
                db.close()
                with application(exe, str(profile)) as (app, hwnd), sync_playwright() as pw:
                    browser = pw.chromium.connect_over_cdp(wait(endpoint, "WebView2 inspector"))
                    page = wait(lambda: next((p for c in browser.contexts for p in c.pages if "scroll" in p.title().lower()), None), "fixture tab")

                    def delivered(urls):
                        return page.evaluate("""async urls => Promise.all(urls.map(async u => {
                            try {return (await (await fetch(u)).text()) === 'delivered'}
                            catch {return false}
                        }))""", urls)

                    def visit(host):
                        page.goto(url(host))
                        page.wait_for_function("document.title === 'Shield fixture'")
                        page.wait_for_function("flag => (getComputedStyle(document.querySelector('.ad-slot')).display === 'none') === flag", arg=enabled)
                        assert page.locator("#regular").is_visible()

                    visit("news.example.test")
                    cosmetic_states = page.evaluate("""() => {
                        const probes = [];
                        function probe(tag, attrs) {
                            const node = document.createElement(tag);
                            Object.assign(node, attrs);
                            document.body.append(node);
                            probes.push(getComputedStyle(node).display === 'none');
                            node.remove();
                        }
                        for (const className of ['adsbygoogle','ad-slot','ad-slot-container','top-banner-ad-container',
                            'ad-leaderboard','ad-billboard','ad-giga','ad-mpu','ad-mrec','ad-unit','adunit','adslot',
                            'dfp-ad','gpt-ad','w_ad']) probe('div',{className});
                        probe('ins',{className:'adsbygoogle'});
                        for (const id of ['google_ads_fixture','div-gpt-ad-fixture','taboola-fixture','taboola-below-article'])
                            probe('div',{id});
                        for (const domain of ['doubleclick.net','googlesyndication.com','amazon-adsystem.com'])
                            probe('iframe',{src:'about:blank#'+domain});
                        return probes;
                    }""")
                    assert cosmetic_states == [enabled]*len(cosmetic_states)
                    for i in range(0, len(domains), 2):
                        batch = domains[i:i+2]
                        observed = delivered([url(h, "/probe") for h in batch])
                        assert observed == [not enabled] * len(batch), list(zip(batch, observed))
                    assert delivered([url("notdoubleclick.net", "/probe")]) == [True]
                    for host, kind in (("cdn.doubleclick.net","tracker"), ("news.example.test","article")):
                        path = f"/frame/{int(enabled)}/{kind}"
                        page.evaluate("""async src => {
                            const frame = document.createElement('iframe');
                            const loaded = new Promise(resolve => frame.onload = resolve);
                            frame.src = src;
                            document.body.append(frame);
                            await Promise.race([loaded, new Promise(resolve => setTimeout(resolve, 800))]);
                            frame.remove();
                        }""", url(host, path))
                        assert (path in server.frames) == (kind == "article" or not enabled), path
                    if not enabled:
                        continue
                    def site_menu(label):
                        scale = user.GetDpiForWindow(hwnd) / 96
                        user.PostMessageW(hwnd, 0x205, 0, round(65 * scale) << 16 | round(72 * scale))
                        menu(app.pid, hwnd, "Site Information")
                        menu(app.pid, hwnd, label)
                    site_menu("Disable blocking on this site")
                    page.wait_for_function("getComputedStyle(document.querySelector('.ad-slot')).display !== 'none'")
                    assert delivered([url("cdn.doubleclick.net", "/probe")]) == [True]
                    page.reload()
                    assert page.locator(".ad-slot").is_visible()
                    site_menu("Enable blocking on this site")
                    page.wait_for_function("getComputedStyle(document.querySelector('.ad-slot')).display === 'none'")
                    assert delivered([url("cdn.doubleclick.net", "/probe")]) == [False]

                    visit("cdn.segment.com")
                    assert delivered([url("segment.com", "/probe")]) == [True]
                    for host, selectors in (
                        ("www.as.com", [".ad"]), ("www.elpais.com", [".ad"]),
                        ("www.theguardian.com", [".top-fronts-banner-ad-container"]),
                        ("independent.co.uk", ["#billboard-wrapper"]), ("the-independent.com", ["#billboard-wrapper"]),
                        ("edition.cnn.com", [".ad-slot-header__wrapper"]),
                        ("albumoftheyear.org", [".headerAd", ".homePageAdSquare"]),
                        ("old.reddit.com", ["shreddit-ad-post", "shreddit-comments-page-ad", "shreddit-sidebar-ad",
                            "shreddit-dynamic-ad-link", "comment-tree-ad", ".promotedlink"]),
                    ):
                        visit(host)
                        assert page.evaluate("""selectors => selectors.every(selector => {
                            const prefix = selector[0];
                            const node = document.createElement('.#'.includes(prefix) ? 'div' : selector);
                            if (prefix === '.') node.className = selector.slice(1);
                            if (prefix === '#') node.id = selector.slice(1);
                            document.body.append(node);
                            const hidden = getComputedStyle(node).display === 'none';
                            node.remove();
                            return hidden;
                        })""", selectors), host
                    visit("www.youtube.com")
                    paths = ["/api/stats/ads", "/pagead/report", "/ptracking", "/get_midroll_info", "/youtubei/v1/player/ad_break", "/pcs/activeview", "/api/stats/qoe?adformat=1"]
                    assert delivered([url("m.youtube.com", p) for p in paths]) == [False]*len(paths)
                    assert delivered([url("m.youtube.com", "/api/stats/qoe?normal=1"), url("static.doubleclick.net", "/instream/ad_status.js"), url("www.google.com", "/pagead/report"), url("imasdk.googleapis.com", "/sdk.js")]) == [True, True, False, False]
                    visit("neutral.example.test")
                    assert delivered([url("www.google.com", "/pagead/report"), url("imasdk.googleapis.com", "/sdk.js"), url("static.doubleclick.net", "/instream/ad_status.js")]) == [True, True, False]
                    assert page.locator(".ad").is_visible() and page.locator("shreddit-ad-post").is_visible()
        finally:
            server.shutdown()
            server.server_close()
            if previous is None:
                os.environ.pop("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", None)
            else:
                os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = previous
    return {"all_bundled_domains_on_and_off": True, "first_party_and_lookalike": True, "generic_and_site_cosmetics": True, "site_pause_resume_and_reload": True, "third_party_frames": True, "youtube_paths_and_sdk_exceptions": True}


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
