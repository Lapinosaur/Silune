"""Exercise trusted page gestures in a disposable WebView2 data directory."""
import json
import os
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright
from verify_link_preview import wait, windows, user

class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        html=b"<!doctype html><title>Tab fixture</title><a id=link href=/child>Child</a><input id=editor>"
        self.send_response(200);self.send_header("Content-Type","text/html");self.end_headers();self.wfile.write(html)
    def log_message(self,*args): pass

def run(exe):
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-PinGestures-",ignore_cleanup_errors=True) as tmp:
            data=Path(tmp)/"AerisPrototype";data.mkdir()
            origin=f"http://127.0.0.1:{server.server_port}"
            with sqlite3.connect(data/"library.sqlite") as db:
                db.executescript("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO workspace_settings VALUES('tabs.undoReopens',1),('pins.linksNewTab',1),('tabs.newPlace',2); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);")
                db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"active":0,"tabs":[{"url":origin+"/home","pinned":True},{"url":origin+"/loose"}]})])
            db.close()
            with socket.socket() as sock:
                sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
            env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
            proc=subprocess.Popen([str(exe)],env=env)
            try:
                hwnd=wait(lambda:next(iter(windows(proc.pid,"AerisPrototypeWindow")),None),"fixture window")
                def endpoint():
                    try:
                        with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as f:return json.load(f)["webSocketDebuggerUrl"]
                    except OSError:return None
                with sync_playwright() as play:
                    ctx=play.chromium.connect_over_cdp(wait(endpoint,"WebView2 debugger")).contexts[0]
                    def close_child():
                        scale=user.GetDpiForWindow(hwnd)/96
                        point=(round(134*scale)<<16)|round(210*scale)
                        user.PostMessageW(hwnd,0x0201,1,point)
                        user.PostMessageW(hwnd,0x0202,0,point)
                    def page(path):
                        if ctx.pages:ctx.pages[0].wait_for_timeout(50)
                        return next((p for p in ctx.pages if p.url==origin+path),None)
                    original=wait(lambda:page("/home"),"pin home")
                    original.wait_for_function("window[Symbol.for('aeris.pinLinks')]?.mode===2")
                    original.locator("#link").click()
                    child=wait(lambda:page("/child"),"link from pin opened in a separate tab")
                    assert original.url==origin+"/home"
                    close_child()
                    wait(lambda:page("/child") is None,"child tab closed")
                    # The selected tab after closing is the neighbouring loose one.
                    def armed_document():
                        for item in ctx.pages:
                            if item.url.startswith(origin) and item.evaluate("!!window[Symbol.for('aeris.lastTabUndo')] && !window[Symbol.for('aeris.lastTabUndo')].signal.aborted"):return item
                        return None
                    remaining=wait(armed_document,"ready page for close undo")
                    remaining.keyboard.press("Control+z")
                    child=wait(lambda:page("/child"),"non-editable page Ctrl+Z restored tab")
                    close_child()
                    wait(lambda:page("/child") is None,"second close")
                    remaining=wait(armed_document,"selected editor page")
                    editor=remaining.locator("#editor")
                    editor.click()
                    editor.press_sequentially("typed",delay=25)
                    editor.press("Control+z")
                    wait(lambda:editor.input_value()!="typed","editor kept its normal undo")
                    assert page("/child") is None
                user.PostMessageW(hwnd,0x10,0,0);assert proc.wait(10)==0
            finally:
                if proc.poll() is None:
                    proc.terminate();proc.wait()
    finally:server.shutdown();server.server_close()
    return {"pin_link_preserves_pin_and_opens_tab":True,"document_ctrl_z_restores_immediate_close":True,"editor_ctrl_z_keeps_local_undo":True}
if __name__=="__main__":print(json.dumps(run(Path(sys.argv[1]).resolve())))
