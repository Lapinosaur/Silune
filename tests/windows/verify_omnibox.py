"""Verify the native address field over a changing, visible WebView2 page."""
import ctypes
from ctypes import wintypes
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
import time

user = ctypes.windll.user32
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
frames, clicks = 0, 0

class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        global frames, clicks
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if self.path == "/frame":
            frames += 1
        elif self.path == "/click":
            clicks += 1
        else:
            self.wfile.write(b"""<title>Live field fixture</title><body><script>
            document.onclick=()=>fetch('/click');
            let last=0;function frame(t){
              document.body.style.backgroundColor='hsl('+Math.round(t/12)%360+' 80% 55%)';
              if(!document.hidden && t-last>100){last=t;fetch('/frame')}
              requestAnimationFrame(frame)};requestAnimationFrame(frame);
            </script>""")
    def log_message(self,*args):
        pass

def wait(probe, explanation):
    until=time.monotonic()+12
    while time.monotonic()<until:
        value=probe()
        if value: return value
        time.sleep(.05)
    raise AssertionError(explanation)

def top_window(pid):
    found=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def visit(hwnd,_):
        owner=wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd,ctypes.byref(owner))
        name=ctypes.create_unicode_buffer(64)
        user.GetClassNameW(hwnd,name,len(name))
        if owner.value==pid and name.value=="AerisPrototypeWindow": found.append(hwnd)
        return True
    user.EnumWindows(visit,0)
    return next(iter(found),None)

def shortcut(hwnd, key, opened):
    thread=user.GetWindowThreadProcessId(hwnd,None)
    caller=ctypes.windll.kernel32.GetCurrentThreadId()
    assert user.AttachThreadInput(caller,thread,True)
    old=(ctypes.c_ubyte*256)()
    try:
        assert user.GetKeyboardState(old)
        keys=(ctypes.c_ubyte*256).from_buffer_copy(old)
        keys[0x11]=keys[0xa2]=0x80
        assert user.SetKeyboardState(keys)
        user.PostMessageW(hwnd,0x100,ord(key),1)
        wait(opened, "Ctrl+"+key)
    finally:
        user.SetKeyboardState(old)
        user.AttachThreadInput(caller,thread,False)

def bounds(hwnd):
    r=wintypes.RECT()
    assert user.GetWindowRect(hwnd,ctypes.byref(r))
    return r

def move_to_another_monitor(hwnd, edit):
    displays=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HANDLE,wintypes.HDC,
                        ctypes.POINTER(wintypes.RECT),wintypes.LPARAM)
    def collect(monitor, _, rect, __):
        r=rect.contents
        displays.append((monitor,r.left,r.top,r.right,r.bottom))
        return True
    assert user.EnumDisplayMonitors(None,None,collect,0)
    original_monitor=user.MonitorFromWindow(hwnd,2)
    other=next((m for m in displays if m[0]!=original_monitor),None)
    if other is None: return {}
    monitor,left,top,right,bottom=other
    original=bounds(hwnd)
    value=field_text(edit)
    assert user.SetWindowPos(hwnd,None,left+16,top+16,
                             min(original.right-original.left,right-left-32),
                             min(original.bottom-original.top,bottom-top-32),0x14)
    wait(lambda:user.MonitorFromWindow(hwnd,2)==monitor,"browser moved to its second monitor")
    dpi=user.GetDpiForWindow(hwnd)
    wait(lambda:bounds(edit).bottom-bounds(edit).top==round(24*dpi/96),
         "omnibox resized on the destination display")
    assert user.IsWindowVisible(edit) and field_text(edit)==value
    assert user.SetWindowPos(hwnd,None,original.left,original.top,
                             original.right-original.left,original.bottom-original.top,0x14)
    wait(lambda:user.MonitorFromWindow(hwnd,2)==original_monitor,"browser returned to original monitor")
    assert field_text(edit)==value
    return {"omnibox_survives_two_monitor_round_trip":True}

def field_text(edit):
    buf=ctypes.create_unicode_buffer(1024)
    user.SendMessageW(edit,0x0d,len(buf),buf)
    return buf.value

server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
Thread(target=server.serve_forever,daemon=True).start()
url=f"http://127.0.0.1:{server.server_port}/"
try:
    with TemporaryDirectory(prefix="Aeris-Field-",ignore_cleanup_errors=True) as profile:
        data=Path(profile)/"AerisPrototype"
        data.mkdir()
        db=sqlite3.connect(data/"library.sqlite")
        db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
        db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"tabs":[{"url":url}],"active":0})])
        db.commit()
        db.close()
        app=subprocess.Popen([Path(sys.argv[1]).resolve()],env=dict(os.environ,LOCALAPPDATA=profile))
        try:
            wait(lambda:frames>=2,"animated fixture")
            hwnd=wait(lambda:top_window(app.pid),"browser window")
            host=user.FindWindowExW(hwnd,None,"AerisPageHost",None)
            veil=user.FindWindowExW(hwnd,None,"AerisOmniboxVeil",None)
            assert host and veil
            visible=user.IsWindowVisible
            shortcut(hwnd,"L",lambda:visible(veil))
            edit=None
            while True:
                edit=user.FindWindowExW(hwnd,edit,"Edit",None)
                assert edit,"Missing visible address editor"
                if visible(edit): break
            assert visible(host)
            opacity=ctypes.c_ubyte()
            flags=wintypes.DWORD()
            assert user.GetLayeredWindowAttributes(veil,None,ctypes.byref(opacity),ctypes.byref(flags))
            assert opacity.value==189 and flags.value&2
            start=frames
            wait(lambda:frames>=start+3,"page is still animating beneath the address field")
            def child_at(screen_x,screen_y):
                p=wintypes.POINT(screen_x,screen_y)
                user.ScreenToClient(hwnd,ctypes.byref(p))
                return user.ChildWindowFromPointEx(hwnd,p,1)
            vr, er=bounds(veil), bounds(edit)
            assert child_at(vr.left+20,vr.top+20)==veil
            assert child_at((er.left+er.right)//2,(er.top+er.bottom)//2)==edit
            user.SendMessageW(edit,0xb1,0,-1)
            for char in "field probe":
                user.SendMessageW(edit,0x102,ord(char),1)
            assert field_text(edit)=="field probe",field_text(edit)
            movement=move_to_another_monitor(hwnd,edit)
            point=20<<16 | 20
            user.PostMessageW(veil,0x201,1,point)
            user.PostMessageW(veil,0x202,0,point)
            wait(lambda:not visible(veil) and not visible(edit),"outside click dismissed the field")
            assert visible(host) and not clicks
            shortcut(hwnd,"K",lambda:visible(edit) and not visible(host))
            assert not visible(veil) and field_text(edit)==""
            user.PostMessageW(edit,0x100,0x1b,1)
            wait(lambda:not visible(edit) and visible(host),"dismissed tab switcher")
            shortcut(hwnd,"T",lambda:visible(edit) and not visible(host))
            assert not visible(veil) and field_text(edit)==""
            print(json.dumps({**movement, "omnibox_new_tab_and_switcher_unchanged":True,
                "omnibox_live_74_percent_veil":True,
                "omnibox_page_animates_while_editable":True,
                "omnibox_outside_click_dismisses_without_page_click":True}))
        finally:
            if app.poll() is None:
                h=top_window(app.pid)
                if h:user.PostMessageW(h,0x10,0,0)
                app.wait(timeout=10)
finally:
    server.shutdown()
