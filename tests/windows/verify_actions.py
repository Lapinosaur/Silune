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
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                INSERT INTO spaces VALUES(1,1,'Home',NULL),(2,1,'Work & play',NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces',1);
            """)
            state={"tabs":[{"url":f"http://127.0.0.1:{server.server_port}/"}],"active":0}
            theme=os.environ.get("SILUNE_TEST_THEME","light")
            state["dark"]=theme=="dark"
            db.execute("CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
            db.execute("INSERT INTO visual_preferences VALUES('look.system',0)")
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
            presented = "--presented" in sys.argv[2:]
            if presented:
                import win32api
                import win32gui
                cursor = win32gui.GetCursorPos()
                displays = win32api.EnumDisplayMonitors()
                display = next((r for _,_,r in displays if not (r[0]<=cursor[0]<r[2] and r[1]<=cursor[1]<r[3])), displays[0][2])
                win32gui.SetWindowPos(hwnd,0,display[0]+60,display[1]+60,900,750,0x0050)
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
            assert entries["Site information…"] & 3 == 0, entries
            assert entries["Recently closed…"] & 3, entries
            assert entries["Pin tab"] & 3 == 0, entries
            count = user.GetMenuItemCount(handle)
            assert count < 17 and "Move to" in entries, entries
            import win32gui
            from verify_menu_tree import rounded, submenu
            if presented:
                from verify_menu_tree import presented as check_pixels
                user.SendMessageW(menu,0x1e5,0,0)
                time.sleep(.2)
                check_pixels(menu,theme=="dark")
                # Separators share an empty key in entries. Resolve their actual native position.
                for i in range(count):
                    if user.GetMenuItemID(handle,i)==2:
                        user.SendMessageW(menu,0x1e5,i,0)
                        break
                time.sleep(.12)
                check_pixels(menu,theme=="dark")
                user.SendMessageW(menu,0x1e5,0,0)
            rounded(menu)
            move = submenu(app.pid, menu, "Move to")
            rounded(move)
            space = submenu(app.pid, move, "Space")
            rounded(space)
            space_menu = user.SendMessageW(space, 0x1e1, 0, 0)
            assert any(win32gui.GetMenuItemID(space_menu, i) >= 100 for i in range(user.GetMenuItemCount(space_menu)))
            user.PostMessageW(space,0x100,0x25,1)
            wait(lambda: not user.IsWindowVisible(space), "Left closes only the Space submenu")
            user.PostMessageW(move,0x100,0x25,1)
            wait(lambda: not user.IsWindowVisible(move), "Left returns to the tab menu")
            from verify_link_preview import windows
            from verify_option_previews import MenuInfo
            names=list(entries)
            assert names.index("Move to") < names.index("Recently closed…") < names.index("Close tab")
            position=next(i for i in range(count) if user.GetMenuItemID(handle,i)==6)
            info=MenuInfo()
            info.size=ctypes.sizeof(info)
            info.mask=0x100
            assert user.GetMenuItemInfoW(handle,position,True,ctypes.byref(info)) and info.type & 0x100
            user.SendMessageW(menu,0x1e5,position,0)
            def shown_hint():
                for h in windows(app.pid,"Static"):
                    text=ctypes.create_unicode_buffer(256)
                    user.GetWindowTextW(h,text,len(text))
                    if "beside the main browsing area" in text.value:return h
            hint=wait(shown_hint,"Preview for Open in side panel")
            # A second keyboard highlight updates the description without executing a command.
            pos=next(i for i in range(count) if user.GetMenuItemID(handle,i)==1)
            user.SendMessageW(menu,0x1e5,pos,0)
            def pinned_preview():
                buf=ctypes.create_unicode_buffer(256)
                user.GetWindowTextW(hint,buf,len(buf))
                return "pinned in" in buf.value
            wait(pinned_preview,"Preview for Pin tab")
            pictures=os.environ.get("SILUNE_TEST_PICTURES")
            if pictures:
                import win32gui, win32ui
                from PIL import Image
                x,y,right,bottom=win32gui.GetWindowRect(menu)
                raw=win32gui.GetWindowDC(menu)
                source=win32ui.CreateDCFromHandle(raw)
                mem=source.CreateCompatibleDC()
                bmp=win32ui.CreateBitmap()
                try:
                    bmp.CreateCompatibleBitmap(source,right-x,bottom-y)
                    mem.SelectObject(bmp)
                    assert user.PrintWindow(menu,mem.GetSafeHdc(),0)
                    image=Image.frombytes("RGB",(right-x,bottom-y),bmp.GetBitmapBits(True),"raw","BGRX")
                    predominant=max(image.getcolors(image.width*image.height))[1]
                    assert min(predominant)>200 if theme=="light" else max(predominant)<80,(theme,predominant)
                    image.save(Path(pictures)/f"tab-menu-{theme}.png")
                finally:
                    mem.DeleteDC()
                    win32gui.ReleaseDC(menu,raw)
                    win32gui.DeleteObject(bmp.GetHandle())
            time.sleep(.7)
            assert app.poll() is None
            user.PostMessageW(hwnd,0x1f,0,0)
            wait(lambda:not window(app.pid,"#32768"),"The menu did not dismiss")
            show_at(row)
            popup = wait(lambda:window(app.pid,"#32768"),"tab menu reopened")
            submenu(app.pid, submenu(app.pid,popup,"Move to"), "Space")
            from verify_profile_clearing import menu as pick
            pick(app.pid, hwnd, "Work")
            wait(lambda:not window(app.pid,"#32768"),"destination selected")
            user.PostMessageW(hwnd,0x10,0,0)
            assert app.wait(timeout=10)==0
            from contextlib import closing
            with closing(sqlite3.connect(data/"library.sqlite")) as saved:
                state = json.loads(saved.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                assert state.get("space") == 2 and state["tabs"][state["active"]]["url"] == f"http://127.0.0.1:{server.server_port}/", (state.get("space"),state.get("active"),[t["url"] for t in state["tabs"]])
            print(json.dumps({"tab_actions_enabled_and_disabled":True,"native_menu_dismissed_during_title_updates":True,
                              "rounded_root_and_two_nested_menus":True,"selection_updates_contextual_preview":True,"theme":theme}))
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait()
finally:
    server.shutdown()
