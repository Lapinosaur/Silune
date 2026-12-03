"""Open the signed uBlock Origin Lite action on a known site in a disposable profile."""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import tempfile
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_store_offer import ID, LISTING


def verify(executable, screenshot=None):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    site = "https://ubol-fixture.example/"
    extension = f"chrome-extension://{ID}/"
    with tempfile.TemporaryDirectory(prefix="Silune-uBOL-", ignore_cleanup_errors=True) as temp:
        root = Path(temp) / "AerisPrototype"
        root.mkdir()
        with sqlite3.connect(root / "library.sqlite") as db:
            db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"active":0,
                       "tabs":[{"url":"aeris://scroll"}], "control_density":"Standard"})])
            db.execute("CREATE TABLE extension_pins(profile INTEGER,id TEXT,PRIMARY KEY(profile,id))")
            db.execute("INSERT INTO extension_pins VALUES(1,?)", [ID])
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with (patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}"),
              application(str(executable), temp) as (process, hwnd), sync_playwright() as pw):
            def connect():
                try:
                    return pw.chromium.connect_over_cdp(f"http://127.0.0.1:{port}", timeout=800)
                except Exception:
                    return None

            context = wait(connect, "WebView2").contexts[0]
            page = context.pages[0]
            context.route("https://chromewebstore.google.com/**",
                          lambda route: route.fulfill(body="<title>Store</title>", content_type="text/html"))
            context.route(site + "**", lambda route: route.fulfill(
                body='<title>Test</title><a target="_blank" href="/">Open again</a>', content_type="text/html"))
            page.goto(LISTING)
            offer = user.GetDlgItem(hwnd, 0x75A)
            wait(lambda: user.IsWindowVisible(offer), "signed package offer")
            user.PostMessageW(offer, 0xF5, 0, 0)

            def review():
                for dialog in windows(process.pid, "#32770"):
                    title = ctypes.create_unicode_buffer(128)
                    user.GetWindowTextW(dialog, title, len(title))
                    if title.value == "Install signed extension":
                        return dialog

            dialog = wait(review, "signed package consent")
            labels = []
            for child in windows(process.pid, "Static", dialog):
                value = ctypes.create_unicode_buffer(2048)
                user.GetWindowTextW(child, value, len(value))
                labels.append(value.value)
            assert any(ID in label and "Requested capabilities" in label for label in labels)
            user.PostMessageW(dialog, 0x111, 6, user.GetDlgItem(dialog, 6))
            wait(lambda: not user.IsWindowVisible(offer), "installation")
            page.goto(site)
            bounds = wintypes.RECT()
            user.GetClientRect(hwnd, ctypes.byref(bounds))
            scale = user.GetDpiForWindow(hwnd) / 96
            point = (round(bounds.bottom - 25 * scale) << 16) | round(211 * scale)
            user.PostMessageW(hwnd, 0x201, 1, point)
            user.PostMessageW(hwnd, 0x202, 0, point)

            def find_popup():
                page.wait_for_timeout(60)
                return next((p for p in context.pages if p.url == extension + "popup.html"), None)

            popup = wait(find_popup, "uBOL popup")
            wait(lambda: popup.evaluate("""() => document.querySelector('#hostname')?.textContent
                 === 'ubol-fixture.example' && !document.body.classList.contains('busy')"""),
                 "uBOL displays the caller's hostname")
            result = popup.evaluate("""async () => {
                const active = {active: true, currentWindow: true};
                const [owner] = await chrome.tabs.query(active);
                const [ordinary] = await chrome.tabs.query({url:'https://ubol-fixture.example/*'});
                const [callback] = await new Promise(resolve => chrome.tabs.query(active, resolve));
                const unrelated = await chrome.tabs.query({...active, url:'https://other.example/*'});
                const data = await chrome.runtime.sendMessage({
                    what:'popupPanelData', origin:'https://ubol-fixture.example', hostname:'ubol-fixture.example'
                });
                return {version:chrome.runtime.getManifest().version, realOwner:owner?.id===ordinary?.id &&
                    owner?.windowId===ordinary?.windowId && owner?.url==='https://ubol-fixture.example/',
                    callback:callback?.id===ordinary?.id, unrelatedFiltered:unrelated.length===0,
                    hostGranted:await chrome.permissions.contains({origins:['https://ubol-fixture.example/*']}),
                    workerLevel:data?.level};
            }""")
            assert result["realOwner"] and result["callback"] and result["unrelatedFiltered"], result
            assert result["hostGranted"] and isinstance(result["workerLevel"], int), result
            if screenshot:
                popup.screenshot(path=str(screenshot))
            # Reduce the level for this disposable origin so no extra capability is requested.
            popup.locator('.filteringModeSlider span[data-level="1"]').click()
            result["siteModeChanged"] = wait(lambda: popup.evaluate("""async () => {
                const data = await chrome.runtime.sendMessage({what:'popupPanelData',
                    origin:'https://ubol-fixture.example', hostname:'ubol-fixture.example'});
                return data?.level===1;
            }"""), "uBOL saved the site's mode")
            for handle in windows(process.pid, "AerisExtensionPopup"):
                user.PostMessageW(handle, 0x10, 0, 0)
            page.get_by_role("link", name="Open again").click()
            def twins():
                page.wait_for_timeout(70)
                return len([p for p in context.pages if p.url == site]) == 2
            wait(twins, "two documents at the same address")
            user.PostMessageW(hwnd, 0x201, 1, point)
            user.PostMessageW(hwnd, 0x202, 0, point)
            duplicate_popup = wait(find_popup, "action for duplicate URLs")
            result["duplicateUnbound"] = duplicate_popup.evaluate("""async () => {
                const [active] = await chrome.tabs.query({active:true,currentWindow:true});
                return active?.url===location.href;
            }""")
            assert result["duplicateUnbound"], result
            return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("executable", type=Path)
    parser.add_argument("--screenshot", type=Path)
    args = parser.parse_args()
    print(json.dumps(verify(args.executable.resolve(), args.screenshot), indent=2))
