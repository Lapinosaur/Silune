"""Exercise the native search entry point against an offline Google verification fixture."""

import hashlib
import json
import os
import socket
import sqlite3
import sys
import tempfile
from pathlib import Path
from unittest.mock import patch
from urllib.parse import urlsplit, parse_qs

from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_windows_setup import endpoint

ORIGIN = "https://www.google.com"
IPS = ["192.0.2.18", "2001:db8::7", "::ffff:192.0.2.19"]
FIXTURE = """<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1">
<div style="max-width:400px"><hr><form id=captcha-form action="/sorry/index" method=post>
<iframe title="Verification widget" src="https://widget.invalid/verify" width=275 height=77></iframe>
<input type=hidden name=continue value="/search?q=fixture">
</form><hr><div style="font-size:13px"><b>About this page</b><p>Google asks you to verify this search.</p>
IP address: 192.0.2.18<br>Time: 2026-01-10T22:13:10Z
</div></div><div id=late></div>"""

def search(hwnd, pid, text):
    edit = chord(hwnd, ord("L"), lambda: next(iter(windows(pid, "Edit", hwnd)), None))
    user.SendMessageW(edit, 0x0C, 0, text)
    user.PostMessageW(edit, 0x100, 13, 1)
    return edit


def verify(exe, pictures):
    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root,
        sync_playwright() as pw,
    ):
        store = Path(root) / "AerisPrototype"
        store.mkdir()
        with sqlite3.connect(store / "library.sqlite") as db:
            db.executescript("""CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0);""")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        flags = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --proxy-server=http://127.0.0.1:1"
        with (
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
            application(exe, root, "--open-full", "about:blank") as (process, hwnd),
        ):
            ctx = pw.chromium.connect_over_cdp(
                wait(lambda: endpoint(port), "fixture debugger")
            ).contexts[0]
            requests = []

            def route(req):
                url = urlsplit(req.request.url)
                if url.hostname == "www.google.com" and url.path == "/sorry/index" and req.request.method == "POST":
                    assert req.request.post_data == "continue=%2Fsearch%3Fq%3Dfixture"
                    req.fulfill(content_type="text/html", body="<p>Local validation accepted</p>",
                                headers={"Set-Cookie": "fixture_verified=yes; Secure; HttpOnly; SameSite=Lax; Path=/; Max-Age=600"})
                elif url.hostname == "www.google.com" and url.query == "case=challenge":
                    req.fulfill(status=429, content_type="text/html", body=(
                        '<form action="/sorry/index" method="post">'
                        '<div class="g-recaptcha"><iframe title="Verification widget" '
                        'src="https://widget.invalid/verify"></iframe></div>'
                        '<b>About this page</b><p>IP address: 192.0.2.18</p></form>'
                    ))
                elif url.query == "case=results":
                    req.fulfill(content_type="text/html", body='<main id="search">Results for 192.0.2.18</main>')
                elif url.path == "/sorry":
                    req.fulfill(status=429, content_type="text/html", body='<p>IP address: 192.0.2.18</p>')
                elif url.hostname == "www.google.com" and url.path == "/search":
                    requests.append(parse_qs(url.query)["q"])
                    if "fixture_verified=yes" in (req.request.header_value("cookie") or ""):
                        req.fulfill(content_type="text/html", body="<main id=search>Fixture results</main>")
                        return
                    # Emulate a challenge landing without contacting the provider.
                    req.fulfill(
                        content_type="text/html",
                        body="<script>location.replace('/sorry/index')</script>",
                    )
                elif url.hostname == "widget.invalid":
                    req.fulfill(
                        content_type="text/html",
                        body='<label><input type="checkbox"> Verification widget fixture</label>',
                    )
                elif url.path in ["/sorry/index", "/ordinary"]:
                    req.fulfill(
                        content_type="text/html",
                        body=FIXTURE,
                        headers={
                            "Content-Security-Policy": "style-src 'none'; frame-src https://widget.invalid"
                        },
                    )
                else:
                    req.abort()

            ctx.route("**/*", route)
            page = wait(
                lambda: next(iter(ctx.pages), None) or (ctx.cookies() and None),
                "web tab",
            )
            search(hwnd, process.pid, "silune search fixture")
            page.wait_for_url("**/sorry/index", timeout=12000)
            heading = page.get_by_role("heading", name="Verify your search")
            heading.wait_for()
            assert page.get_by_role("button", name="Show IP address").count() == 1
            assert "IPv6" not in page.locator("body").inner_text()
            assert page.locator(".silune-check-origin").inner_text() == "www.google.com"
            pictures.mkdir(exist_ok=True, parents=True)
            colours = {}
            for mode in ["light", "dark"]:
                page.emulate_media(color_scheme=mode)
                colours[mode] = page.locator("[data-silune-check]").evaluate(
                    "e=>getComputedStyle(e).backgroundColor"
                )
                page.locator("[data-silune-check]").screenshot(
                    path=pictures / f"verification-{mode}.png"
                )
            assert colours["light"] != colours["dark"]
            page.locator("#late").evaluate(
                "(el, ip)=>el.append('IPv6 address: '+ip+' ')", IPS[1]
            )
            page.locator("#late").evaluate(
                "(el, ip)=>el.append('Another address: '+ip)", IPS[2]
            )
            buttons = page.get_by_role("button", name="Show IP address")
            page.wait_for_function(
                "document.querySelectorAll('.silune-ip').length === 3"
            )
            assert buttons.count() == 3
            assert all(ip not in page.locator("body").inner_text() for ip in IPS)
            assert all(ip not in page.locator("body").aria_snapshot() for ip in IPS)
            assert "22:13:10" in page.locator("body").inner_text()
            first = page.locator(".silune-ip button").first
            overlay = first.locator(".overlay")
            page.mouse.move(0, 0)
            assert first.inner_text() == "••••••"
            assert overlay.evaluate("e => getComputedStyle(e).opacity") == "0"
            first.hover()
            assert overlay.evaluate("e => getComputedStyle(e).opacity") == "1"
            assert overlay.evaluate("""e => {
                const a = e.getBoundingClientRect(), b = e.firstChild.getBoundingClientRect();
                return getComputedStyle(e).backgroundColor !== 'rgba(0, 0, 0, 0)' &&
                    Math.abs(a.left + a.right - b.left - b.right) < 2 &&
                    Math.abs(a.top + a.bottom - b.top - b.bottom) < 2;
            }""")
            assert IPS[0] not in page.locator("body").inner_text()
            first.focus()
            first.press("Space")
            assert (
                first.inner_text() == IPS[0]
                and IPS[1] not in page.locator("body").inner_text()
            )
            first.press("Enter")
            assert first.get_attribute("aria-label") == "Show IP address"
            page.locator(".silune-ip button").nth(1).click()
            assert page.locator(".silune-ip button").nth(1).inner_text() == IPS[1]
            page.locator(".silune-ip button").nth(1).click()
            first.click()
            page.evaluate("window.dispatchEvent(new PageTransitionEvent('pagehide', {persisted:true}))")
            assert first.inner_text() == "••••••"
            frame = page.frame_locator("iframe")
            assert frame.locator("input").count() == 1
            assert frame.locator(".silune-ip").count() == 0
            assert page.locator("form").evaluate(
                "f => [f.method, f.getAttribute('action'), f.elements.continue.value]"
            ) == ["post", "/sorry/index", "/search?q=fixture"]
            assert requests == [["silune search fixture"]], requests
            page.locator("form").evaluate("f => f.requestSubmit()")
            page.get_by_text("Local validation accepted").wait_for()
            edit = search(hwnd, process.pid, "second fixture query")
            page.get_by_text("Fixture results").wait_for()
            # The Windows autorepeat message can already be queued when the address field closes.
            user.SendMessageW(edit, 0x100, 13, (1 << 30) | 1)
            page.wait_for_timeout(300)
            assert requests == [["silune search fixture"], ["second fixture query"]]
            for address in [ORIGIN + "/ordinary", "https://lookalike.test/sorry/index"]:
                page.goto(address)
                assert not page.locator("[data-silune-check]").count()
                assert IPS[0] in page.locator("body").inner_text()
            for path in ["/sorry", "/sorry/index?case=challenge", "/search?case=challenge"]:
                assert page.goto(ORIGIN + path).status == 429
                spoiler = page.get_by_role("button", name="Show IP address")
                spoiler.wait_for(timeout=4000)
                assert IPS[0] not in page.locator("body").inner_text()
                assert IPS[0] not in page.locator("body").aria_snapshot()
                spoiler.click()
                revealed = page.get_by_role("button", name="Hide IP address", exact=False)
                assert revealed.inner_text() == IPS[0]
                revealed.press("Enter")
                assert IPS[0] not in page.locator("body").inner_text()
                if "challenge" in path:
                    box = page.frame_locator("iframe").get_by_role("checkbox")
                    box.check()
                    assert box.is_checked()
            page.goto(ORIGIN + "/search?case=results")
            assert IPS[0] in page.locator("main").inner_text()
            assert not page.locator(".silune-ip").count()
            result = {
                "executable_sha256": hashlib.sha256(Path(exe).read_bytes()).hexdigest(),
                "one_request_per_submitted_query": True,
                "next_search_sends_first_party_validation_cookie": True,
                "ipv4_only_fixture_shows_one_disclosure": True,
                "network": "Intercepted locally; Google was not contacted",
                "ipv4_ipv6_and_dynamic_mapped_address_hidden": True,
                "mask_absent_from_accessibility_tree": True,
                "click_space_enter_reveal_and_hide": True,
                "form_and_embedded_widget_preserved": True,
                "unrelated_origin_and_path_unmodified": True,
                "http_429_masks_without_form_or_id_and_within_form": True,
                "challenge_at_search_url_preserves_checkbox": True,
                "ordinary_search_results_unmodified": True,
                "card_colours": colours,
            }
        # Sessions written by older builds can point directly at an expired challenge.
        with sqlite3.connect(store / "library.sqlite") as db:
            state = {"active":0, "tabs":[{"url":ORIGIN + "/sorry/index?q=fixture-token", "title":"Old verification"}]}
            db.execute("INSERT OR REPLACE INTO session(id,state) VALUES(1,?)", [json.dumps(state)])
        with (
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
            application(exe, root),
        ):
            ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "restored debugger")).contexts[0]
            page = wait(lambda: next(iter(ctx.pages), None) or (ctx.cookies() and None), "restored tab")
            session = ctx.new_cdp_session(page)

            def restored_destinations():
                return [entry["url"] for entry in session.send("Page.getNavigationHistory")["entries"]]

            # The offline proxy will display an error document. Check the actual navigation URL.
            wait(lambda: ORIGIN + "/" in restored_destinations(), "Google home restored")
            assert all("/sorry" not in url for url in restored_destinations())
            assert any(c["name"] == "fixture_verified" and c["httpOnly"] for c in ctx.cookies(ORIGIN))
            result["legacy_challenge_restored_to_google_home_and_cookie_retained"] = True
        return result


if __name__ == "__main__":
    print(json.dumps(verify(sys.argv[1], Path(sys.argv[2])), indent=2))
