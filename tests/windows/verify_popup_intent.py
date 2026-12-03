"""Verify first-click pop-up protection with actual trusted Chromium input and local TLS origins."""
import json
import os
import socket
import sqlite3
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application, chord
from verify_link_preview import wait, user, windows
from verify_profile_clearing import menu
from verify_shield import spki
from verify_update_transport import tls_context
from verify_windows_setup import endpoint


def run(exe):
    visited = []
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            visited.append(self.path)
            base = f"https://provider.example.test:{self.server.server_port}"
            if self.path == "/start":
                body = f"""<title>Intent fixture</title>
                    <button id=first onclick="window.open('{base}/first-ad','','width=340,height=240')">Play</button>
                    <button id=ad onclick="window.open('{base}/later-ad','aeris-link-front')">Continue playback</button>
                    <button id=once onclick="window.grant=window.open('{base}/permission','grant','width=340,height=240')">Supplement</button>
                    <a id=promoted target=_blank href="https://serve.popads.net:{self.server.server_port}/promoted">Promotion</a>
                    <a id=real target=_blank href="{base}/requested">Article</a>
                    <a id=ctrl href="{base}/modified">Open later</a>
                    <button id=login onclick="window.auth=window.open('{base}/oauth2/authorize','sign-in','width=340,height=240')">Sign in</button>
                    <button id=replay onclick="window.open('{base}/replayed',window.lastName,'width=340,height=240')">Continue playback</button>
                    <script>addEventListener('message', e => window.lastName=e.data);</script>"""
            elif self.path == "/oauth2/authorize":
                body = "<title>Sign in fixture</title><script>opener.postMessage(window.name,'*')</script>"
            else:
                body = "<title>Requested destination</title>"
            self.send_response(200)
            self.send_header("Content-Type","text/html")
            self.end_headers()
            try: self.wfile.write(body.encode())
            except BrokenPipeError: pass
        def log_message(self,*_): pass
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp, sync_playwright() as pw:
        root = Path(tmp)
        data = root/"AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data/"library.sqlite") as db:
            db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            db.execute("INSERT INTO session VALUES(1,?)",(json.dumps({"shield":True,"active":0,"tabs":[{"url":"aeris://scroll"}]}),))
            db.execute("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
            db.execute("INSERT INTO desktop_settings VALUES('updates.schedule',0)")
        db.close()
        service=ThreadingHTTPServer(("127.0.0.1",0),Handler)
        ssl,_=tls_context(root)
        service.socket=ssl.wrap_socket(service.socket,server_side=True)
        threading.Thread(target=service.serve_forever,daemon=True).start()
        try:
            with socket.socket() as sock:
                sock.bind(("127.0.0.1",0))
                port=sock.getsockname()[1]
            args=f'--remote-debugging-port={port} --no-proxy-server --host-resolver-rules="MAP * 127.0.0.1" --ignore-certificate-errors-spki-list={spki(root)}'
            source=f"https://news.example.test:{service.server_port}/start"
            with patch.dict(os.environ,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args), application(exe,tmp) as (proc,hwnd):
                browser=pw.chromium.connect_over_cdp(wait(lambda:endpoint(port),"WebView2"))
                page=wait(lambda:next((p for ctx in browser.contexts for p in ctx.pages if "scroll" in p.title().lower()),None),"fixture")
                page.goto(source)
                page.locator("#first").click()
                page.locator("#ad").click()
                page.locator("#login").click()
                page.wait_for_function("typeof lastName==='string' && lastName.startsWith('silune-action.')")
                page.evaluate("window.auth.close()")
                page.locator("#replay").click()
                page.locator("#promoted").click()
                scale=user.GetDpiForWindow(hwnd)/96
                user.PostMessageW(hwnd,0x205,0,round(65*scale)<<16|round(72*scale))
                menu(proc.pid,hwnd,"Site information")
                menu(proc.pid,hwnd,"Site protection")
                menu(proc.pid,hwnd,"Pop-ups")
                menu(proc.pid,hwnd,"Allow next pop-up")
                page.locator("#ctrl").click(modifiers=["Control"])
                wait(lambda:"/modified" in visited,"Ctrl+click")
                page.locator("#once").click()
                wait(lambda:"/permission" in visited,"one allowed pop-up")
                page.evaluate("window.grant.close()")
                page.locator("#once").click()
                page.locator("#real").click()
                wait(lambda:"/requested" in visited,"trusted anchor")
                assert visited.count("/permission")==1,visited
                assert all(p not in visited for p in ("/first-ad","/later-ad","/replayed","/promoted")),visited
                # The user can navigate directly to the same listed host in the address field.
                edit=chord(hwnd,ord("L"),lambda:next(iter(windows(proc.pid,"Edit",hwnd)),None))
                user.SendMessageW(edit,0x0c,0,f"https://serve.popads.net:{service.server_port}/direct-visit")
                user.PostMessageW(edit,0x100,13,1)
                wait(lambda:"/direct-visit" in visited,"explicit address-bar navigation")
                return {"first_click_and_forged_action_blocked":True,"typed_listed_host_allowed":True,"ordinary_link":True,"modified_link":True,
                        "ad_destination_blocked":True,"one_popup_grant_survives_genuine_link":True,"explicit_oauth_window":True,"spent_window_name_rejected":True}
        finally:
            service.shutdown()
            service.server_close()


if __name__=="__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve())),indent=2))
