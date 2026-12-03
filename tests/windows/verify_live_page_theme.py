"""Verify five internal pages retain their documents and form state through a native theme change."""
import ctypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import urllib.request
from unittest.mock import patch
from playwright.sync_api import sync_playwright
import win32gui
from verify_browser_controls import application, user
from verify_link_preview import wait


def verify(exe, route, title):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        profile = Path(temp) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("""CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
            INSERT INTO desktop_settings VALUES('welcome_complete',1);""")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"active":0,"side_width":232,"settings_page":"themes","tabs":[{"url":"aeris://"+route}]})])
        db.close()
        with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port}"), application(str(exe),temp) as (proc,hwnd), sync_playwright() as pw:
            def endpoint():
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version", timeout=1) as response:
                        return json.load(response)["webSocketDebuggerUrl"]
                except OSError:
                    return None
            ctx = pw.chromium.connect_over_cdp(wait(endpoint,"debugger")).contexts[0]
            def documents():
                docs = {page.title():page for page in ctx.pages}
                if title in docs:
                    return docs
            docs = wait(documents,"live internal pages")
            palette = "() => getComputedStyle(document.documentElement).getPropertyValue('--page-ground').trim()"
            first = docs[title].evaluate(palette)
            assert first.startswith("#")
            for page in docs.values():
                page.evaluate("window.themeProbe = true")
            search = docs[title].locator("input[type=search]").first
            if search.count():
                search.fill("keep this query")
            scale = user.GetDpiForWindow(hwnd)/96
            width, height = win32gui.GetClientRect(hwnd)[2:]
            def click(x,y):
                point = (round(y*scale)<<16) | round(x*scale)
                for message in (0x201,0x202):
                    user.SendMessageW(hwnd,message,int(message == 0x201),point)
            click(22,height/scale-22)
            wait(lambda:user.IsWindowVisible(user.GetDlgItem(hwnd,380)), "Settings open")
            left = 232 + 225
            cell = min(70.,(width/scale-36-left)/9)
            click(left + 3.5*cell,112)
            for name,page in docs.items():
                wait(lambda:page.evaluate(palette) not in ("",first),f"{name} live palette")
                assert page.evaluate("window.themeProbe === true"), name
                if name != "New tab":
                    style = page.evaluate("""() => {
                        const probe = document.createElement('span'); probe.style.color='var(--page-ground)';
                        document.body.append(probe); const ground = getComputedStyle(probe).color; probe.remove();
                        return [ground, getComputedStyle(document.body).backgroundColor,getComputedStyle(document.documentElement).backgroundColor];
                    }""")
                    assert style[0] in style[1:], (name,style)
            if search.count():
                assert search.input_value() == "keep this query"
    print("Verified live colours and preserved state on " + title, flush=True)


if __name__ == "__main__":
    for route,title in [("history","History"),("bookmarks","Bookmarks"),("downloads","Downloads"),("welcome","Welcome to Silune"),("start","New tab")]:
        verify(Path(sys.argv[1]).resolve(),route,title)
