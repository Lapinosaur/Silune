"""Verify that releasing the live browser preview restores the current settings search."""
import ctypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import win32gui
from verify_browser_controls import application, user
from verify_link_preview import wait
from unittest.mock import patch
from playwright.sync_api import sync_playwright
from verify_windows_setup import endpoint
from verify_color_picker import value

def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        profile = Path(temp) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);")
            db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"tabs":[{"url":"aeris://history"}]})])
        db.close()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        with (
            patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"),
            application(str(exe),temp) as (_,window),
            sync_playwright() as playwright,
        ):
            ctx = playwright.chromium.connect_over_cdp(wait(lambda: endpoint(port), "fixture debugger")).contexts[0]
            wait(lambda: any(page.title() == "History" for page in ctx.pages), "restored History document")
            field = wait(lambda: user.GetDlgItem(window,380),"settings field")
            scale = user.GetDpiForWindow(window)/96
            _,_,width,height = win32gui.GetClientRect(window)
            open_settings = ((height-round(22*scale))<<16)|round(22*scale)
            for message in (0x201,0x202):
                assert user.PostMessageW(window,message,int(message==0x201),open_settings)
            wait(lambda:user.IsWindowVisible(field),"settings open")
            user.SendMessageW(field,0x0c,0,"glass")
            point=(round(29*scale)<<16)|(width-round(209*scale))
            # Mouse input is queued by Windows. Synchronous cross-thread messages can
            # instead enter the window procedure during WebView2 initialization.
            for end_message in (0x202,0x1f):
                assert user.PostMessageW(window,0x201,1,point)
                wait(lambda:not user.IsWindowVisible(field),"live browser visible")
                assert user.PostMessageW(window,end_message,0,point)
                wait(lambda:user.IsWindowVisible(field),f"settings restored for {end_message:#x}")
                assert value(field)=="glass"
    print("Live preview restored the settings query on release and on capture cancellation.")

if __name__=="__main__":
    verify(Path(sys.argv[1]).resolve())
