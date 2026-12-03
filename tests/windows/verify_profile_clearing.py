"""Check profile and Space clearing through native menus and real web storage on loopback."""
import ctypes
import json
import os
import sqlite3
import sys
import tempfile
import threading
import time
from contextlib import contextmanager
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows


def menu(pid, hwnd, prefix, choose=True):
    def item():
        for popup in windows(pid, "#32768"):
            handle = user.SendMessageW(popup, 0x1e1, 0, 0)
            for i in range(user.GetMenuItemCount(handle)):
                label = ctypes.create_unicode_buffer(256)
                user.GetMenuStringW(handle, i, label, len(label), 0x400)
                if label.value.startswith(prefix):
                    return popup, handle, i
        return None
    try:
        popup, handle, i = wait(item, "menu item " + prefix)
    except AssertionError:
        details=[]
        for pop in windows(pid,"#32768"):
            h=user.SendMessageW(pop,0x1e1,0,0)
            for n in range(user.GetMenuItemCount(h)):
                label=ctypes.create_unicode_buffer(256);user.GetMenuStringW(h,n,label,len(label),0x400);details.append(label.value)
        for box in windows(pid,"#32770"):
            for child in windows(pid,"Static",box):
                label=ctypes.create_unicode_buffer(256);user.GetWindowTextW(child,label,256);details.append(label.value)
        raise AssertionError(f"Waiting for {prefix}; visible options: {details}")

    enabled = not (user.GetMenuState(handle, i, 0x400) & 3)
    if choose:
        assert enabled, prefix
        # Activate the actual menu item even on a non-input desktop. A posted
        # Enter can instead go to the focused Settings field or remain unhandled.
        bounds = wintypes.RECT()
        assert user.GetMenuItemRect(0, handle, i, ctypes.byref(bounds))
        x = (bounds.left + bounds.right) // 2
        y = (bounds.top + bounds.bottom) // 2
        point = ((y & 0xffff) << 16) | (x & 0xffff)
        mn_button_down, mn_button_up = 0x01ed, 0x01ef
        user.SendMessageW(popup, mn_button_down, i, point)
        assert user.PostMessageW(popup, mn_button_up, i, point)
    return enabled


def command(pid, hwnd, name):
    edit = chord(hwnd, ord("L"), lambda: next(iter(windows(pid, "Edit", hwnd)), None))
    user.SendMessageW(edit, 0x0c, 0, ">" + name)
    user.PostMessageW(edit, 0x100, 13, 1)


def run(exe):
    reports = {}
    resources = {}
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            path = urlsplit(self.path).path
            if path.startswith("/asset/"):
                resources[path] = resources.get(path, 0) + 1
                self.send_response(200)
                self.send_header("Cache-Control","max-age=3600")
                self.send_header("Content-Type","text/plain")
                self.end_headers()
                self.wfile.write(b"cached resource")
                return
            html = """<title>Storage fixture</title><script>(async()=>{
            let [mode,space]=location.pathname.split('/').slice(1);
            if(mode==='seed'){
                document.cookie='token='+space+';path=/;max-age=3600';
                localStorage.setItem('token',space);
                await (await caches.open('sample')).put('/saved',new Response(space));
            }
            await (await fetch('/asset/'+space)).text();
            const value=await caches.match('/saved');
            await fetch('/report',{method:'POST',body:JSON.stringify([location.pathname,document.cookie,localStorage.token||'',value?await value.text():''])});
            })()</script>"""
            self.send_response(200)
            self.send_header("Cache-Control","no-store")
            self.send_header("Content-Type","text/html")
            self.end_headers()
            self.wfile.write(html.encode())
        def do_POST(self):
            key,*values = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            reports[key] = values
            self.send_response(204)
            self.end_headers()
        def log_message(self,*_):
            pass
    server=ThreadingHTTPServer(("127.0.0.1",0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    checks={}
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-Store-Scope-",ignore_cleanup_errors=True) as root:
            data=Path(root)/"AerisPrototype";data.mkdir()
            db=sqlite3.connect(data/"library.sqlite")
            db.executescript("""
              CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
              CREATE TABLE profiles(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
              INSERT INTO profiles VALUES(1,'Personal'),(2,'Other profile');
              CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
              INSERT INTO spaces VALUES(1,1,'Home',NULL),(2,1,'Separate',NULL),(3,2,'Other',NULL);
              CREATE TABLE isolated_spaces(space INTEGER PRIMARY KEY);
              INSERT INTO isolated_spaces VALUES(2);
            """)
            @contextmanager
            def visit(space,mode):
                path=f"/{mode}/{space}"
                reports.pop(path,None)
                state={"active":0,"space":space,"tabs":[{"url":f"http://127.0.0.1:{server.server_port}"+path}]}
                db.execute("INSERT OR REPLACE INTO session VALUES(1,?)",[json.dumps(state)]);db.commit()
                with application(exe,root) as (proc,hwnd):
                    value=wait(lambda:reports.get(path),"storage report "+path)
                    yield proc.pid,hwnd,value
            for space in (1,2,3):
                with visit(space,"seed") as (_,_,seen):
                    v=str(space)
                    assert seen==["token="+v,v,v],(space,seen)

            def clear(pid,hwnd,what,scope=None):
                for attempt in range(3):
                    try:
                        command(pid,hwnd,"Clear browsing data")
                        menu(pid,hwnd,what)
                        if scope:menu(pid,hwnd,scope)
                        dialog=wait(lambda:next(iter(windows(pid,"#32770")),None),"confirm clearing")
                        break
                    except AssertionError:
                        if attempt==2 or windows(pid,"#32770"):
                            raise
                        # If the menu loses activation before its submenu is shown,
                        # no confirmation was sent. Reopen the same user command.
                        user.SendMessageW(hwnd,0x1f,0,0)
                        user.PostMessageW(hwnd,0x100,27,1)
                        time.sleep(.15)
                user.PostMessageW(dialog,0x111,6,0)
                wait(lambda:not windows(pid,"#32770"),"clearing started")
            def history(store):
                k="aeris://history" if store==1 else f"{store}/aeris://history"
                return db.execute("SELECT url FROM entries WHERE kind=?",[k]).fetchall()
            with visit(1,"first") as (pid,hwnd,_):
                assert history(-2) and history(1) and history(2)
                clear(pid,hwnd,"Browsing history","Separate")
                wait(lambda:not history(-2),"selected Space history cleared")
                assert history(1) and history(2)
                checks["clear_selected_isolated_history"]=True
                clear(pid,hwnd,"Cached files")
                # Cache clearing completes asynchronously; opening a fresh isolated store may take a moment.
                time.sleep(2)
            for space in (1,2,3):
                with visit(space,"after-cache") as (_,_,seen):
                    v=str(space)
                    assert seen==["token="+v,v,v if space==3 else ""],(space,seen)
                    assert resources[f"/asset/{space}"]==(1 if space==3 else 2),(space,resources)
            checks["clear_disk_and_cache_storage_across_profile_spaces"]=True
            checks["cache_clear_preserves_signins_and_other_profile"]=True
            with visit(2,"clear") as (pid,hwnd,_):
                clear(pid,hwnd,"Cookies and site data")
                time.sleep(2)
                clear(pid,hwnd,"Browsing history","All Spaces")
                wait(lambda:not history(1) and not history(-2),"profile-wide history cleared")
                assert history(2)
            checks["clear_all_history_in_profile_only"]=True
            for space in (1,2,3):
                with visit(space,"after-data") as (_,_,seen):
                    assert seen==(["token=3","3","3"] if space==3 else ["","",""]),(space,seen)
            checks["site_storage_clear_includes_unopened_spaces_and_keeps_other_profile"]=True
            db.close()
    finally:
        server.shutdown();server.server_close()
    return checks

if __name__=="__main__":print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))

