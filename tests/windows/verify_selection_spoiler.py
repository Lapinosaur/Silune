"""Exercise temporary selection masks through the actual WebView2 context menu."""

import os
from pathlib import Path
import socket
import sys
import tempfile
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import wait
from native_context_menu import invoke_context_item
from verify_windows_setup import endpoint


ARTICLE = '<p id="line">Left <em>secret</em> <a href="#link">address</a> right</p>'
URL = "https://article.test/read"
CHILD = "https://other.test/frame"


def hide_line(scope):
    line = scope.locator("#line")
    line.locator("em").click()
    line.evaluate("""p => {
        const range = document.createRange();
        range.setStart(p.firstChild, 2);
        range.setEnd(p.lastChild, 3);
        getSelection().removeAllRanges();
        getSelection().addRange(range);
    }""")
    line.locator("em").click(button="right")
    wait(lambda: invoke_context_item("Hide selected text"), "native selection command")
    hidden = line.get_by_role("button", name="Show selected text", exact=True)
    hidden.first.wait_for(timeout=5000)
    assert hidden.count() == 4
    assert "secret" not in line.inner_text() and "address" not in line.aria_snapshot()
    assert line.inner_text().startswith("Le") and line.inner_text().endswith("ght")
    return line


def verify(executable):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    flags = f"--remote-debugging-port={port} --proxy-server=http://127.0.0.1:1"
    with (
        tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as profile,
        patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=flags),
        application(str(executable), profile, "--open-full", "about:blank"),
        sync_playwright() as pw,
    ):
        ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port), "fixture debugger")).contexts[0]
        ctx.route("**/*", lambda r: r.fulfill(content_type="text/html",
                  body=ARTICLE + (f'<iframe src="{CHILD}"></iframe>' if r.request.url == URL else "")))
        page = ctx.pages[0]
        page.goto(URL)
        line = hide_line(page)
        line.locator("a button").click()
        assert line.locator("em button").inner_text() == "secret"
        assert line.locator("a button").inner_text() == "address" and page.url == URL
        line.locator("a button").press("Space")
        assert line.locator("em button").inner_text() == "••••••"
        child = page.frame_locator("iframe")
        child_line = hide_line(child)
        child_line.locator("button").first.press("Enter")
        assert child_line.locator("em button").inner_text() == "secret"
        assert line.locator("em button").get_attribute("aria-pressed") == "false"
        assert page.evaluate("localStorage.length + sessionStorage.length") == 0
        page.goto("https://article.test/next")
        page.go_back()
        assert page.locator("#line").inner_text() == "Left secret address right"
        assert page.locator("[data-silune-spoiler]").count() == 0
        hide_line(page)
        page.reload()
        assert page.locator("#line").inner_text() == "Left secret address right"
        assert page.locator("[data-silune-spoiler]").count() == 0


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve())
    print("Native selection menu, grouped masks, iframe isolation, reveal, re-hide and navigation passed.")
