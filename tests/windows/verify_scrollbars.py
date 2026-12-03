"""Exercise the scrollbar setting and nested scroll owners in an isolated WebView2."""

import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
from urllib.request import urlopen

from playwright.sync_api import sync_playwright
from verify_address_line import value
from verify_browser_controls import application
from verify_download_folder import click
from verify_link_preview import user, wait


def verify(executable):
    observations = {}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        data = Path(root) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.execute(
                "CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)"
            )
            db.execute(
                "INSERT INTO session VALUES(1,?)",
                [json.dumps({"active": 0, "tabs": [{"url": "aeris://scroll"}]})],
            )
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        previous = os.environ.get("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS")
        os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = (
            f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
        )

        def endpoint():
            try:
                with urlopen(
                    f"http://127.0.0.1:{port}/json/version", timeout=1
                ) as response:
                    return json.load(response)["webSocketDebuggerUrl"]
            except OSError:
                return None

        try:
            with application(executable, root) as (_, hwnd), sync_playwright() as pw:
                browser = pw.chromium.connect_over_cdp(
                    wait(endpoint, "WebView2 inspector")
                )
                page = wait(
                    lambda: next(
                        (
                            p
                            for c in browser.contexts
                            for p in c.pages
                            if "Scroll test" in p.title()
                        ),
                        None,
                    ),
                    "test tab",
                )
                page.route(
                    "https://scroll.example.test/**",
                    lambda route: route.fulfill(
                        content_type="text/html",
                        body="""
                    <!doctype html><style>body{margin:0;height:5000px}
                    .box{position:fixed;top:12px;left:12px;width:140px;height:100px;overflow:auto}
                    #b{left:172px}.box div{width:700px;height:800px}</style>
                    <div class="box" id="a"><div>First</div></div><div class="box" id="b"><div>Second</div></div>""",
                    ),
                )
                page.goto("https://scroll.example.test/page")
                rect = wintypes.RECT()
                user.GetClientRect(hwnd, ctypes.byref(rect))
                footer = rect.bottom * 96 / user.GetDpiForWindow(hwnd) - 20
                field = user.GetDlgItem(hwnd, 380)

                def toggle(enabled):
                    click(hwnd, 21, footer)
                    wait(lambda: user.IsWindowVisible(field), "Settings opened")
                    user.SendMessageW(field, 0x0C, 0, "scrollbars.fade")
                    user.PostMessageW(field, 0x100, 13, 1)
                    wait(lambda: value(field) == "", "matching setting focused")
                    user.PostMessageW(hwnd, 0x100, 0x20, 1)

                    def changed():
                        setting = db.execute(
                            "SELECT value FROM visual_preferences WHERE key='scrollbars.fade'"
                        ).fetchone()
                        return setting and bool(setting[0]) == enabled

                    wait(changed, "native scrollbar preference")
                    click(hwnd, 21, footer)
                    wait(lambda: not user.IsWindowVisible(field), "Settings closed")

                with sqlite3.connect(data / "library.sqlite") as db:

                    def gutters():
                        return page.evaluate("""() => ({
                            root: innerWidth - document.documentElement.clientWidth,
                            nested: a.offsetWidth - a.clientWidth
                        })""")

                    before = gutters()
                    native = page.locator("#a").evaluate(
                        "e=>getComputedStyle(e).scrollbarWidth"
                    )
                    toggle(True)
                    page.wait_for_function(
                        "getComputedStyle(a).scrollbarWidth === 'thin'"
                    )
                    page.emulate_media(reduced_motion="no-preference")
                    idle_width = page.locator("#a").evaluate("e=>e.clientWidth")
                    enabled_gutters = gutters()
                    page.mouse.move(50, 50)
                    page.mouse.wheel(0, 105)
                    page.wait_for_function(
                        "a.scrollTop > 0 && a.hasAttribute('data-aeris-scrolling')"
                    )
                    assert page.evaluate(
                        "!b.hasAttribute('data-aeris-scrolling') && !document.documentElement.hasAttribute('data-aeris-scrolling') && getComputedStyle(a).scrollbarColor !== getComputedStyle(b).scrollbarColor"
                    )
                    assert page.locator("#a").evaluate("e=>e.clientWidth") == idle_width
                    page.wait_for_function(
                        "a.getAnimations().some(anim => anim.effect.getKeyframes().some(frame => frame.scrollbarColor))"
                    )
                    page.wait_for_function(
                        "!a.hasAttribute('data-aeris-scrolling') && getComputedStyle(a).scrollbarColor === getComputedStyle(b).scrollbarColor"
                    )
                    observations[
                        "wheel_reveals_only_the_scrolled_container_then_hides_its_thumb"
                    ] = True
                    observations["thumb_fades_without_resizing_the_scroller"] = True
                    page.emulate_media(reduced_motion="reduce")
                    page.wait_for_function(
                        "getComputedStyle(document.documentElement).scrollBehavior === 'auto'"
                    )
                    page.evaluate("window.scrollTo(0,180)")
                    assert page.evaluate("window.scrollY") == 180
                    page.evaluate(
                        "b.scrollLeft=75; window.scrollTo({top:240, behavior:'instant'})"
                    )
                    page.wait_for_function(
                        "b.scrollLeft === 75 && b.hasAttribute('data-aeris-scrolling') && document.documentElement.hasAttribute('data-aeris-scrolling')"
                    )
                    assert page.evaluate("!a.hasAttribute('data-aeris-scrolling')")
                    page.wait_for_function(
                        "!b.hasAttribute('data-aeris-scrolling') && !document.documentElement.hasAttribute('data-aeris-scrolling')"
                    )
                    observations[
                        "horizontal_and_document_scroll_have_independent_owners"
                    ] = True
                    page.emulate_media(forced_colors="active")
                    page.wait_for_function(
                        "matchMedia('(forced-colors: active)').matches"
                    )
                    assert (
                        page.locator("#a").evaluate(
                            "e=>getComputedStyle(e).scrollbarWidth"
                        )
                        == native
                    )
                    observations["forced_colors_retains_native_scrollbars"] = True
                    page.emulate_media(
                        forced_colors="none", reduced_motion="no-preference"
                    )
                    page.wait_for_function(
                        "getComputedStyle(document.documentElement).scrollBehavior === 'smooth'"
                    )
                    positions = page.evaluate("""async () => {
                        const positions = [];
                        const start = performance.now();
                        window.scrollTo(0, 640);
                        while (scrollY !== 640 && performance.now() - start < 3000) {
                            await new Promise(requestAnimationFrame);
                            positions.push(scrollY);
                        }
                        return positions;
                    }""")
                    assert (
                        positions
                        and positions[-1] == 640
                        and any(240 < y < 640 for y in positions)
                    ), positions
                    observations[
                        "root_scroll_interpolates_and_reduced_motion_scrolls_immediately"
                    ] = True
                    toggle(False)
                    page.wait_for_function(
                        "!document.getElementById('aeris-appearance-sheet')"
                    )
                    assert (
                        page.locator("#a").evaluate(
                            "e=>getComputedStyle(e).scrollbarWidth"
                        )
                        == native
                    )
                    page.evaluate("a.scrollTop += 100")
                    page.wait_for_timeout(150)
                    assert page.locator("[data-aeris-scrolling]").count() == 0
                    observations[
                        "settings_toggle_restores_live_page_and_removes_listeners"
                    ] = True
                    assert gutters() == before
                    observations["measured_gutter_px"] = {
                        "original": before,
                        "fade_enabled": enabled_gutters,
                        "after_disabling": gutters(),
                    }
        finally:
            if previous is None:
                os.environ.pop("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", None)
            else:
                os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = previous
    return observations


if __name__ == "__main__":
    print(json.dumps(verify(str(Path(sys.argv[1]).resolve())), indent=2))
