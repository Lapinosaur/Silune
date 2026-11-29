"""Select a download folder in native Settings and check real WebView2 downloads after restart."""
import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Event, Thread
from verify_link_preview import wait, windows, user

def click(hwnd, x, y):
    scale = user.GetDpiForWindow(hwnd) / 96
    point = round(y * scale) << 16 | round(x * scale)
    user.PostMessageW(hwnd, 0x201, 1, point)
    user.PostMessageW(hwnd, 0x202, 0, point)

def verify(executable):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    ready = Event()
    phase = [0]
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header("Cache-Control", "no-store")
            if self.path.startswith("/file/"):
                self.send_header("Content-Type", "application/octet-stream")
                self.send_header("Content-Disposition", f'attachment; filename="phase-{phase[0]}.txt"')
                data = self.path.encode()
            elif self.path == "/phase":
                ready.set()
                data = str(phase[0]).encode()
            else:
                self.send_header("Content-Type", "text/html")
                data = b"""<title>Download folder fixture</title><script>
let seen=0;setInterval(async()=>{const n=Number(await (await fetch('/phase')).text());
if(n && n!==seen){seen=n;location.href='/file/'+n}},250)</script>"""
            self.end_headers()
            try: self.wfile.write(data)
            except OSError: pass
        def log_message(self, *_): pass
    server = ThreadingHTTPServer(("127.0.0.1",0),Handler)
    Thread(target=server.serve_forever,daemon=True).start()
    try:
        with TemporaryDirectory(prefix="Aeris-DownloadFolder-",ignore_cleanup_errors=True) as tmp:
            chosen = Path(tmp)/"Selected downloads"
            chosen.mkdir()
            data = Path(tmp)/"AerisPrototype"
            data.mkdir()
            with sqlite3.connect(data/"library.sqlite") as db:
                db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
                state = {"settings_page":"general","tabs":[{"url":f"http://127.0.0.1:{server.server_port}/"}]}
                db.execute("INSERT INTO session VALUES(1,?)",[json.dumps(state)])
            db.close()
            for run in (1,2):
                ready.clear()
                phase[0] = 0
                app = subprocess.Popen([str(executable)],env=dict(os.environ,LOCALAPPDATA=tmp))
                try:
                    hwnd = wait(lambda: next(iter(windows(app.pid,"AerisPrototypeWindow")),None),"window")
                    assert ready.wait(16),"local fixture page"
                    if run == 1:
                        client = wintypes.RECT()
                        user.GetClientRect(hwnd,ctypes.byref(client))
                        height = client.bottom * 96 / user.GetDpiForWindow(hwnd)
                        click(hwnd,21,height-20)
                        wait(lambda: user.IsWindowVisible(user.GetDlgItem(hwnd,380)),"Settings search")
                        click(hwnd,265,142)
                        for cancel in (False,True):
                            click(hwnd,610,165)
                            picker = wait(lambda:next(iter(windows(app.pid,"#32770")),None),"folder dialog")
                            if cancel:
                                user.PostMessageW(picker,0x111,2,0)
                            else:
                                def input_field():
                                    return next((h for h in windows(app.pid,"Edit",picker) if user.GetDlgCtrlID(h) in (1001,1148,1152)),None)
                                field = wait(input_field,"folder input")
                                user.SendMessageW(field,0xb1,0,-1)
                                user.SendMessageW(field,0xc2,1,str(chosen))
                                user.PostMessageW(field,0x100,0x0d,1)
                                def folder_reached():
                                    if not user.IsWindowVisible(picker):return True
                                    for bar in windows(app.pid,"ToolbarWindow32",picker):
                                        title = ctypes.create_unicode_buffer(1024)
                                        user.SendMessageW(bar,0x0d,len(title),title)
                                        if chosen.name in title.value:return True
                                    return False
                                wait(folder_reached,"folder selected")
                                if user.IsWindowVisible(picker):
                                    user.PostMessageW(user.GetDlgItem(picker,1),0xf5,0,0)
                            wait(lambda:not windows(app.pid,"#32770"),"folder dialog closed")
                        click(hwnd,21,height-20)
                    phase[0]=run
                    target=chosen/f"phase-{run}.txt"
                    wait(lambda:target.is_file() and target.read_bytes()==f"/file/{run}".encode(),"download in selected folder")
                    user.PostMessageW(hwnd,0x10,0,0)
                    assert app.wait(15)==0
                finally:
                    if app.poll() is None:
                        app.terminate()
                        app.wait()
    finally:
        server.shutdown()
        server.server_close()
    return {"folder_changed_via_native_settings":True,"cancel_keeps_selected_folder":True,"folder_preserved_after_restart":True}
if __name__=="__main__":
    print(json.dumps(verify(Path(sys.argv[1]).resolve())))
