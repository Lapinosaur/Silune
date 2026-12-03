"""Check that an action from an extension with no permissions cannot learn the site's URL."""
import argparse
import base64
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import tempfile
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import user, wait


def verify(executable):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    site = "https://ubol-fixture.example/"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        root = Path(temp)
        extension = root / "fixture"
        extension.mkdir()
        public_key = subprocess.check_output(["node", "-e", """
            const {publicKey} = require('node:crypto').generateKeyPairSync('rsa', {modulusLength:2048});
            process.stdout.write(publicKey.export({type:'spki',format:'der'}).toString('base64'));
        """], text=True)
        digest = hashlib.sha256(base64.b64decode(public_key)).hexdigest()[:32]
        extension_id = "".join(chr(97 + int(n, 16)) for n in digest)
        (extension / "manifest.json").write_text(json.dumps({
            "manifest_version": 3, "name": "Permission fixture", "version": "1", "key": public_key,
            "action": {"default_popup": "popup.html"},
        }), encoding="utf-8")
        (extension / "popup.html").write_text("<title>Restricted action</title><p>Fixture</p>", encoding="utf-8")
        data = root / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"active":0,
                       "tabs":[{"url":"aeris://scroll"}],"control_density":"Standard"})])
            db.execute("CREATE TABLE extension_pins(profile INTEGER,id TEXT,PRIMARY KEY(profile,id))")
            db.execute("INSERT INTO extension_pins VALUES(1,?)", [extension_id])
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        args = f'--remote-debugging-port={port} --load-extension="{extension}"'
        with (patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args),
              application(str(executable), temp) as (_, hwnd), sync_playwright() as pw):
            def connect():
                try:
                    return pw.chromium.connect_over_cdp(f"http://127.0.0.1:{port}", timeout=700)
                except Exception:
                    return None
            context = wait(connect, "WebView2").contexts[0]
            page = context.pages[0]
            context.route(site + "**", lambda route: route.fulfill(body="<title>Restricted fixture</title>",
                                                                    content_type="text/html"))
            page.goto(site)
            box = wintypes.RECT()
            user.GetClientRect(hwnd, ctypes.byref(box))
            scale = user.GetDpiForWindow(hwnd) / 96

            def click(x, y):
                point = (round(y * scale) << 16) | round(x * scale)
                user.PostMessageW(hwnd, 0x201, 1, point)
                user.PostMessageW(hwnd, 0x202, 0, point)
                page.wait_for_timeout(500)

            # Opening Extensions refreshes the list of development extensions loaded at startup.
            footer = box.bottom / scale - 24
            click(25, footer)
            click(265, 406)
            click(25, footer)
            click(211, footer)
            url = f"chrome-extension://{extension_id}/popup.html"
            def locate():
                page.wait_for_timeout(60)
                return next((p for p in context.pages if p.url == url), None)
            popup = wait(locate, "unprivileged action popup")
            checks = popup.evaluate("""async () => {
                const granted = await chrome.permissions.getAll();
                const [current] = await chrome.tabs.query({active:true,currentWindow:true});
                const tabs = await chrome.tabs.query({});
                return {emptyGrants:granted.origins.length===0 && granted.permissions.length===0,
                        popupUnbound:current?.url===location.href,
                        siteUrlRedacted:tabs.some(t=>t.id!==current?.id && t.url===undefined)
                                         && tabs.every(t=>t.url===undefined || t.url===location.href)};
            }""")
            assert all(checks.values()), checks
            return checks


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("executable", type=Path)
    print(json.dumps(verify(parser.parse_args().executable.resolve()), indent=2))
