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
from stream_banners import check_stream_banners
from verify_browser_controls import application
from verify_link_preview import user, wait
from verify_profile_clearing import menu
from verify_update_transport import tls_context


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if "stream-frame=" in self.path:
            self.server.stream_requests.add((self.headers["Host"].split(":")[0], self.path))
        if self.path.startswith("/frame"):
            self.server.frames.add(self.path)
        if self.path == "/" or self.path.startswith("/frame"):
            data = b"<title>Shield fixture</title><div class='ad-slot'>Generic slot</div><div class='ad'>Site slot</div><shreddit-ad-post>Promoted</shreddit-ad-post><div id='regular'>Article</div>"
            if self.path == "/frame/interstitial":
                data += b"<dialog class='ad-interstitial'>Advertisement</dialog><script>document.querySelector('dialog').showModal()</script>"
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
    # Unit tests cover every name and suffix. Sample across the complete sorted list
    # in a real WebView; thousands of TLS listeners are unnecessary for this integration check.
    sampled = sorted(set(domains[::max(1,len(domains)//40)] + [domains[-1], "doubleclick.net", "serve.popads.net"]))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        root = Path(tmp)
        server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        server.frames = set()
        server.stream_requests = set()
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

                    visit("kaa.lt")
                    check_stream_banners(page, enabled)
                    for host, resource, ad in [
                        ("kaa.lt","/cat", True), ("kaa.lt","/dog", True), ("animeapp.org","/iframe/slot", True),
                        ("krussdomi.com","/cat-player/player", False), ("disqus.kaa.lt","/comments", False),
                    ]:
                        path = f"{resource}?stream-frame={int(enabled)}"
                        page.evaluate("""src => new Promise(resolve => {
                            const frame = document.createElement('iframe');
                            frame.onload = () => { frame.remove(); resolve(); };
                            frame.src = src; document.body.append(frame);
                        })""", url(host, path))
                        assert ((host, path) in server.stream_requests) == (not ad or not enabled), (host, resource)
                    assert page.goto(url("kaa.lt", "/dog")).status == 200
                    visit("news.example.test")
                    def ad_cover():
                        page.evaluate("""() => {
                            document.body.style.minHeight = '300vh';
                            document.body.style.overflow = 'hidden';
                            const cover = document.createElement('section');
                            cover.className = 'ad-interstitial';
                            cover.setAttribute('role','dialog');
                            cover.setAttribute('aria-modal','true');
                            cover.style.cssText = 'position:fixed;inset:0;background:white;z-index:99999';
                            cover.textContent = 'Sponsored placement';
                            document.body.append(cover);
                        }""")

                    ad_cover()
                    assert page.locator(".ad-interstitial").is_visible() != enabled
                    assert page.evaluate("getComputedStyle(document.body).overflowY") == ("auto" if enabled else "hidden")
                    if enabled:
                        page.locator("#regular").click(timeout=2000)
                        page.mouse.wheel(0, 500)
                        page.wait_for_function("window.scrollY > 0")
                    # A simultaneously open consent dialog must retain its own scroll lock.
                    assert page.evaluate("""() => {
                        let d = document.createElement('dialog');
                        d.setAttribute('aria-label','Privacy choices'); document.body.append(d);
                        d.showModal(); const allowed = d.matches(':modal') && getComputedStyle(document.body).overflowY === 'hidden';
                        d.close(); d.remove(); return allowed;
                    }""")
                    page.locator(".ad-interstitial").evaluate("e=>e.remove()")
                    assert page.evaluate("getComputedStyle(document.body).overflowY") == "hidden"
                    page.evaluate("document.body.removeAttribute('style'); window.scrollTo(0,0)")
                    assert page.evaluate("""() => {
                        const d = document.createElement('dialog'); d.setAttribute('aria-label','Advertisement');
                        document.body.append(d); d.showModal(); const open = d.matches(':modal');
                        d.close(); d.remove(); return open;
                    }""") != enabled
                    page.goto(url("news.example.test","/frame/interstitial"))
                    page.wait_for_function("flag => document.querySelector('dialog').matches(':modal') === !flag", arg=enabled)
                    if enabled:
                        page.locator("#regular").click(timeout=2000)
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
                            'dfp-ad','gpt-ad','w_ad','ad-banner','sidebar-ad']) probe('div',{className});
                        probe('ins',{className:'adsbygoogle'});
                        probe('iframe',{title:'Advertisement'});
                        const slot = document.createElement('aside');
                        slot.dataset.adSlot='sponsor'; document.body.append(slot);
                        probes.push(getComputedStyle(slot).display === 'none'); slot.remove();
                        for (const id of ['google_ads_fixture','div-gpt-ad-fixture','taboola-fixture','taboola-below-article'])
                            probe('div',{id});
                        for (const domain of ['doubleclick.net','googlesyndication.com','amazon-adsystem.com'])
                            probe('iframe',{src:'about:blank#'+domain});
                        return probes;
                    }""")
                    assert cosmetic_states == [enabled]*len(cosmetic_states)
                    for i in range(0, len(sampled), 2):
                        batch = sampled[i:i+2]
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
                    page.evaluate("""src => {
                        const f = document.createElement('iframe'); f.id='player';f.src=src;document.body.append(f);
                    }""", url("www.youtube.com", "/frame/player"))
                    player = page.frame_locator("#player")
                    player.locator("#regular").wait_for()
                    player.locator("body").evaluate("""body => {
                        body.insertAdjacentHTML('beforeend','<ytd-ad-slot-renderer>Sponsored result</ytd-ad-slot-renderer><video width=80 height=45></video>');
                    }""")
                    assert player.locator("video").is_visible()
                    slot = player.locator("ytd-ad-slot-renderer")
                    slot.wait_for(state="hidden" if enabled else "visible")
                    player.locator("body").evaluate("""(body, url) => {
                        const f = document.createElement('iframe'); f.id='nested'; f.src=url; body.append(f);
                    }""", url("second.example.test", "/frame/nested"))
                    nested = player.frame_locator("#nested")
                    nested.locator("#regular").wait_for()
                    nested.locator(".ad-slot").wait_for(state="hidden" if enabled else "visible")
                    if not enabled:
                        continue
                    def site_menu(label):
                        scale = user.GetDpiForWindow(hwnd) / 96
                        user.PostMessageW(hwnd, 0x205, 0, round(65 * scale) << 16 | round(72 * scale))
                        menu(app.pid, hwnd, "Site information")
                        menu(app.pid, hwnd, label)
                    site_menu("Site protection")
                    menu(app.pid, hwnd, "Ads and trackers")
                    menu(app.pid, hwnd, "Allow this visit")
                    slot.wait_for(state="visible")
                    nested.locator(".ad-slot").wait_for(state="visible")
                    ad_cover()
                    assert page.locator(".ad-interstitial").is_visible()
                    assert page.evaluate("getComputedStyle(document.body).overflowY") == "hidden"
                    assert delivered([url("serve.popads.net","/probe")]) == [True]
                    page.reload()
                    assert delivered([url("serve.popads.net","/probe")]) == [True]
                    visit("second.example.test")
                    visit("news.example.test")
                    assert delivered([url("serve.popads.net","/probe")]) == [False]
                    site_menu("Site protection")
                    menu(app.pid, hwnd, "Ads and trackers")
                    menu(app.pid, hwnd, "Always allow")
                    page.wait_for_function("getComputedStyle(document.querySelector('.ad-slot')).display !== 'none'")
                    assert delivered([url("cdn.doubleclick.net", "/probe")]) == [True]
                    page.reload()
                    assert page.locator(".ad-slot").is_visible()
                    site_menu("Site protection")
                    menu(app.pid, hwnd, "Ads and trackers")
                    menu(app.pid, hwnd, "Block")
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
                        ("www.youtube.com", ["ytd-ad-slot-renderer", "ytd-in-feed-ad-layout-renderer", "ytd-promoted-sparkles-web-renderer",
                            "ytd-action-companion-ad-renderer", ".ytp-ad-overlay-container"]),
                        ("m.youtube.com", ["ytm-promoted-sparkles-web-renderer"]),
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
                    page.evaluate("""() => {
                        document.body.insertAdjacentHTML('beforeend','<ytd-rich-item-renderer id="ad-card"><div id="content"><ytd-ad-slot-renderer>Ad</ytd-ad-slot-renderer></div></ytd-rich-item-renderer><ytd-rich-item-renderer id="video-card">Video</ytd-rich-item-renderer><button class="ytp-ad-skip-button">Skip</button><video width="120" height="90"></video>');
                    }""")
                    assert not page.locator("#ad-card").is_visible()
                    for selector in ["#video-card", ".ytp-ad-skip-button", "video"]:
                        assert page.locator(selector).is_visible()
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
    return {"sampled_domains_on_and_off": len(sampled), "bundled_domains": len(domains), "first_party_and_lookalike": True, "generic_and_site_cosmetics": True, "site_pause_resume_and_reload": True, "third_party_frames": True, "youtube_paths_and_sdk_exceptions": True, "sponsored_cards_and_player_overlays": True, "interstitial_pointer_scroll_and_native_modals": True, "nested_frames_follow_top_site_permission": True, "stream_banners_and_reserved_space": True, "stream_ad_frames_blocked_player_and_comments_delivered": True}


if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())), indent=2))
