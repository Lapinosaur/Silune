"""Inspect the native tab actions menu while WebView2 is sending page events."""
import ctypes
from contextlib import contextmanager
from ctypes import wintypes
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

user = ctypes.windll.user32
user.SendMessageW.restype = ctypes.c_ssize_t
seen = Event()
class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type","text/html")
        self.end_headers()
        self.wfile.write(b"<title>Actions</title><script>setInterval(()=>document.title='Actions '+Date.now(),90)</script>")
        seen.set()
    def log_message(self,*args):
        pass

def wait(test, message):
    until=time.monotonic()+12
    while time.monotonic()<until:
        value=test()
        if value: return value
        time.sleep(.05)
    raise RuntimeError(message)

def window(pid, name):
    result=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(handle, _):
        owner=wintypes.DWORD()
        user.GetWindowThreadProcessId(handle,ctypes.byref(owner))
        if owner.value==pid:
            cls=ctypes.create_unicode_buffer(96)
            user.GetClassNameW(handle,cls,len(cls))
            if cls.value==name: result.append(handle)
        return True
    user.EnumWindows(visit,0)
    return result[0] if result else None

@contextmanager
def temporary_profile():
    folder=TemporaryDirectory(prefix="Aeris-Actions-")
    try:
        yield folder.name
    finally:
        # WebView2 can hold its profile files briefly after the host exits.
        for attempt in range(100):
            try:
                folder.cleanup()
                break
            except OSError as exc:
                if exc.winerror not in (5,32,145) or attempt==99: raise
                time.sleep(.1)

exe=Path(sys.argv[1]).resolve()
server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
Thread(target=server.serve_forever,daemon=True).start()
try:
    with temporary_profile() as root:
        startup=subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow=0
        data=Path(root)/"AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data/"library.sqlite") as db:
            db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            state={"tabs":[{"url":f"http://127.0.0.1:{server.server_port}/"}],"active":0}
            db.execute("INSERT INTO session VALUES(1,?)",[json.dumps(state)])
        db.close()
        app=subprocess.Popen([exe],env=dict(os.environ,LOCALAPPDATA=root),startupinfo=startup)
        try:
            assert seen.wait(12)
            hwnd=wait(lambda:window(app.pid,"AerisPrototypeWindow"),"Missing browser window")
            scale=user.GetDpiForWindow(hwnd)/96
            # A new profile contains one web tab above an otherwise empty sidebar.
            def show_at(y):
                point=round(72*scale) | (round(y*scale)<<16)
                user.PostMessageW(hwnd,0x205,0,point)
            menu=None
            for row in (65,96,128):
                show_at(row)
                time.sleep(.3)
                menu=window(app.pid,"#32768")
                if menu: break
            assert menu, "Tab actions did not open"
            # MN_GETHMENU exposes the HMENU of the native popup window.
            handle=user.SendMessageW(menu,0x1e1,0,0)
            entries={}
            for index in range(user.GetMenuItemCount(handle)):
                label=ctypes.create_unicode_buffer(160)
                user.GetMenuStringW(handle,index,label,len(label),0x400)
                entries[label.value]=user.GetMenuState(handle,index,0x400)
            assert entries["Site Information…"] & 3 == 0, entries
            assert entries["Recently closed…"] & 3, entries
            assert entries["Pin tab"] & 3 == 0, entries
            time.sleep(.7)
            assert app.poll() is None
            user.PostMessageW(hwnd,0x1f,0,0)
            wait(lambda:not window(app.pid,"#32768"),"The menu did not dismiss")
            user.PostMessageW(hwnd,0x10,0,0)
            assert app.wait(timeout=10)==0
            print(json.dumps({"tab_actions_enabled_and_disabled":True,"native_menu_dismissed_during_title_updates":True}))
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait()
finally:
    server.shutdown()
