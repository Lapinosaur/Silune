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
        html="<!doctype html><title>Swipe fixture</title>"+("<style>body{width:2800px}</style>" if self.path=="/wide" else "")+ "".join(f"<a target=_blank id={name} href=/{name}>{name}</a> " for name in ["child","wide","history"])
        html=html.encode()
        self.send_response(200);self.send_header("Content-Type","text/html");self.end_headers();self.wfile.write(html)
    def log_message(self,*args): pass

def run(exe):
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-Swipe-",ignore_cleanup_errors=True) as tmp:
            data=Path(tmp)/"AerisPrototype";data.mkdir()
            origin=f"http://127.0.0.1:{server.server_port}"
            with sqlite3.connect(data/"library.sqlite") as db:
                db.executescript("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);")
                db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"active":0,"tabs":[{"url":origin+"/home" ,"pinned":True}]})])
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
                    def page(path):
                        if ctx.pages:ctx.pages[0].wait_for_timeout(50)
                        return next((p for p in ctx.pages if p.url==origin+path),None)
                    original=wait(lambda:page("/home"),"pin home")
                    def armed(p):
                        return p.evaluate("Boolean(window[Symbol.for('aeris.backSwipe')] && !window[Symbol.for('aeris.backSwipe')].signal.aborted)")
                    def wheel(p):
                        cdp=ctx.new_cdp_session(p)
                        cdp.send("Input.dispatchMouseEvent",{"type":"mouseWheel","x":170,"y":100,"deltaX":-190,"deltaY":0})

                    assert not armed(original)
                    wheel(original);original.wait_for_timeout(300)
                    assert page("/home")
                    def open_link(name):
                        original.locator("#"+name).click()
                        child=wait(lambda:page("/"+name),"opened "+name)
                        wait(lambda:armed(child),"swipe armed "+name)
                        return child
                    child=open_link("child");wheel(child)
                    wait(lambda:page("/child") is None,"back gesture closed child tab")
                    touch=open_link("child")
                    touch_cdp=ctx.new_cdp_session(touch)
                    touch_cdp.send("Emulation.setTouchEmulationEnabled",{"enabled":True,"maxTouchPoints":1})
                    for kind,x in [("touchStart",8),("touchMove",40),("touchMove",110),("touchMove",170),("touchEnd",0)]:
                        touch_cdp.send("Input.dispatchTouchEvent",{"type":kind,"touchPoints":([] if not x else [{"x":x,"y":100}])})
                    wait(lambda:page("/child") is None,"left-edge touch closed child tab")
                    wide=open_link("wide")
                    assert wide.evaluate("document.documentElement.scrollWidth>innerWidth")
                    wheel(wide);wide.wait_for_timeout(350);assert page("/wide")
                    wide.goto(origin+"/next")
                    wide.wait_for_timeout(500)
                    assert not armed(wide)
                    wheel(wide);wide.wait_for_timeout(400);assert not wide.is_closed()
                user.PostMessageW(hwnd,0x10,0,0);assert proc.wait(10)==0
            finally:
                if proc.poll() is None:
                    proc.terminate();proc.wait()
    finally:server.shutdown();server.server_close()
    return {"link_tab_closes_on_back_gesture":True,"touchscreen_edge_swipe_closed_child":True,"horizontal_viewport_preserved":True,"pinned_tab_preserved":True,"existing_navigation_history_preserved":True}
if __name__=="__main__":print(json.dumps(run(Path(sys.argv[1]).resolve())))

