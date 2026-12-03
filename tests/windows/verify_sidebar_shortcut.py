"""Verify Ctrl+B in the native shell, a web document and a rich-text editor."""
import ctypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
from unittest.mock import patch

import win32gui
from playwright.sync_api import sync_playwright

from verify_browser_controls import application, chord, user
from verify_link_preview import wait
from verify_windows_setup import endpoint


def run(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        folder = Path(temp) / "AerisPrototype"
        folder.mkdir()
        with sqlite3.connect(folder / "library.sqlite") as db:
            db.executescript("""
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
            """)
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({
                "side_width":210, "tabs":[{"url":"aeris://history"}]
            })])
        with socket.socket() as sock:
            sock.bind(("127.0.0.1",0))
            port = sock.getsockname()[1]
        args = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
        with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args), application(exe,temp) as (_,hwnd), sync_playwright() as pw:
            ctx = pw.chromium.connect_over_cdp(wait(lambda: endpoint(port),"WebView2")).contexts[0]
            def history():
                ctx.cookies()
                return next((page for page in ctx.pages if page.title()=="History"),None)
            page = wait(history,"History")
            host = wait(lambda: win32gui.FindWindowEx(hwnd,0,"AerisPageHost",None),"page host")
            def width():
                return win32gui.GetClientRect(host)[2]
            original = width()
            chord(hwnd,ord("B"),lambda:width()>original+70)
            chord(hwnd,ord("B"),lambda:width()==original)
            page.locator("h1").click()
            page.keyboard.down("Control")
            page.keyboard.down("b")
            wait(lambda:width()>original+70,"document collapses sidebar")
            page.keyboard.down("b")
            page.keyboard.up("b")
            page.keyboard.up("Control")
            page.keyboard.press("Control+b")
            wait(lambda:width()==original,"document expands sidebar after key repeat")
            page.evaluate("""() => {
                const editor = document.createElement('div');
                editor.contentEditable = 'true';
                document.body.prepend(editor);
                editor.focus();
            }""")
            page.keyboard.press("Control+b")
            page.keyboard.type("Bold")
            assert page.evaluate("document.queryCommandState('bold')") and width()==original
    print("Verified native and document Ctrl+B, key repeat, restored width and editor bold.")


if __name__ == "__main__":
    run(str(Path(sys.argv[1]).resolve()))
