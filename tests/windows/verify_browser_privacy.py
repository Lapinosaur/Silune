"""Check privacy preferences against HTTP requests made by the actual WebView2 runtime.

Usage: python verify_browser_privacy.py Silune.exe report.json
Uses only the Python standard library and a new disposable LOCALAPPDATA directory.
"""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import threading
import time

def run(exe):
    requests = []
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            header = self.headers.get("Sec-GPC")
            requests.append(("GET", self.path, header))
            mime = "text/html"
            if self.path.startswith("/page"):
                body = b'''<!doctype html><title>Privacy fixture</title><script>
                new Worker('/worker.js');
                fetch('/resource?gclid=resource');
                fetch('/post?fbclid=post',{method:'POST',body:'unchanged'});
                setTimeout(()=>fetch('/zoom?ratio='+devicePixelRatio),900);
                </script>'''
            elif self.path == "/worker.js":
                mime = "text/javascript"
                body = b"fetch('/from-worker?fbclid=worker')"
            else:
                body = b"ok"
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)
        def do_POST(self):
            body = self.rfile.read(int(self.headers.get("Content-Length",0))).decode()
            requests.append(("POST", self.path, self.headers.get("Sec-GPC"), body))
            self.send_response(204)
            self.end_headers()
        def log_message(self, *args):
            pass
    server = ThreadingHTTPServer(("127.0.0.1",0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        result={}
        for name, enabled, private in [("enabled",True,False),("disabled",False,False),("private",False,True)]:
            requests.clear()
            with tempfile.TemporaryDirectory(prefix="Search-Privacy-") as tmp:
                dbdir=Path(tmp)/"AerisPrototype"
                dbdir.mkdir()
                with sqlite3.connect(dbdir/"library.sqlite") as db:
                    db.execute("CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                    db.executemany("INSERT INTO browser_options VALUES(?,?)",[("gpc",enabled),("click_ids",enabled),("zoom",150)])
                db.close()
                url=f"http://127.0.0.1:{server.server_port}/page?gclid=remove&utm_source=keep&path=a%2Fb&fbclid=remove"
                args=[str(exe)]
                if private:args.append("--private")
                proc=subprocess.Popen(args+["--open",url],env={**os.environ,"LOCALAPPDATA":tmp})
                try:
                    end=time.monotonic()+24
                    while time.monotonic()<end:
                        if any(x[0]=="POST" for x in requests) and any(x[1].startswith("/zoom?") for x in requests):break
                        time.sleep(.1)
                    signal="1" if enabled or private else None
                    target="/page?utm_source=keep&path=a%2Fb" if enabled or private else url.split(str(server.server_port),1)[1]
                    matches=[p for m,p,*_ in requests if p.startswith("/page?")]
                    result[name]={"navigation":matches==[target],
                                  "subresource":("GET","/resource?gclid=resource",signal) in requests,
                                  "post":("POST","/post?fbclid=post",signal,"unchanged") in requests,
                                  "worker":("GET","/from-worker?fbclid=worker",signal) in requests,
                                  "navigation_gpc":("GET",target,signal) in requests}
                    actual_ratio = next((p.split("=")[-1] for m,p,*_ in requests if p.startswith("/zoom?ratio=")),None)
                    monitor_ratio = ctypes.windll.user32.GetDpiForSystem()/96
                    result[name]["default_zoom"] = actual_ratio is not None and abs(float(actual_ratio)/monitor_ratio-(1 if private else 1.5))<0.02
                    if not all(result[name].values()):raise AssertionError((name, result[name],requests))
                finally:
                    close_window(proc)
    finally:
        server.shutdown()
    return result

def close_window(proc):
    user=ctypes.windll.user32
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def close(hwnd,_):
        pid=wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd,ctypes.byref(pid))
        cls=ctypes.create_unicode_buffer(64)
        user.GetClassNameW(hwnd,cls,len(cls))
        if pid.value==proc.pid and cls.value=="AerisPrototypeWindow":user.PostMessageW(hwnd,0x10,0,0)
        return True
    user.EnumWindows(close,0)
    try:proc.wait(6)
    except subprocess.TimeoutExpired:proc.terminate();proc.wait()
    # Wait for WebView2 child processes to release their profile files.
    time.sleep(1.5)

if __name__=="__main__":
    parser=argparse.ArgumentParser();parser.add_argument("exe",type=Path);parser.add_argument("report",type=Path)
    args=parser.parse_args()
    checks=run(args.exe.resolve())
    args.report.write_text(json.dumps(checks,indent=2)+"\n",encoding="utf-8")
    print(json.dumps(checks))
