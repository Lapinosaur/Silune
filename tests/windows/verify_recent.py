"""Exercise group, batch and window history on an isolated Windows desktop and temporary profile."""
import ctypes
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from verify_link_preview import windows, user, wait

hits=Counter()
class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        hits[self.path]+=1
        b=f"<!doctype html><title>{self.path}</title>Fixture".encode()
        self.send_response(200);self.send_header("Content-Type","text/html");self.send_header("Cache-Control","no-store");self.end_headers();self.wfile.write(b)
    def log_message(self,*args):pass

def run(exe):
    server=ThreadingHTTPServer(("127.0.0.1",0),Site)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    origin=f"http://127.0.0.1:{server.server_port}"
    def tab(path,**props):return dict(url=origin+path,**props)
    def menu(pid,hwnd,y):
        scale=user.GetDpiForWindow(hwnd)/96
        user.PostMessageW(hwnd,0x205,0,round(72*scale)|(round(y*scale)<<16))
        wait(lambda:windows(pid,"#32768"),"native tab menu")
    def open_close(pid):
        from verify_menu_tree import submenu
        submenu(pid, wait(lambda: next(iter(windows(pid,"#32768")),None), "tab menu"), "Close tabs")
    def pick(pid,hwnd,label):
        def find():
            for popup in windows(pid,"#32768"):
                h=user.SendMessageW(popup,0x1e1,0,0)
                for n in range(user.GetMenuItemCount(h)):
                    txt=ctypes.create_unicode_buffer(160)
                    user.GetMenuStringW(h,n,txt,len(txt),0x400)
                    if txt.value.startswith(label) and user.GetMenuState(h,n,0x400)&3==0:return popup,n
        popup,n=wait(find,"enabled menu item "+label)
        user.SendMessageW(popup,0x1e5,n,0);user.PostMessageW(hwnd,0x100,13,1)
    def command(hwnd,key,modifiers,done):
        source=ctypes.windll.kernel32.GetCurrentThreadId()
        owner=user.GetWindowThreadProcessId(hwnd,None)
        assert user.AttachThreadInput(source,owner,True)
        old=(ctypes.c_ubyte*256)()
        try:
            assert user.GetKeyboardState(old)
            keys=(ctypes.c_ubyte*256).from_buffer_copy(old)
            for k in modifiers:keys[k]=0x80
            assert user.SetKeyboardState(keys)
            user.PostMessageW(hwnd,0x100,ord(key),1)
            wait(done,"keyboard command "+key)
        finally:user.SetKeyboardState(old);user.AttachThreadInput(source,owner,False)
    def all_windows():
        result=[]
        @ctypes.WINFUNCTYPE(ctypes.c_bool,ctypes.c_void_p,ctypes.c_void_p)
        def cb(h,_):
            buf=ctypes.create_unicode_buffer(70);user.GetClassNameW(h,buf,len(buf))
            if buf.value=="AerisPrototypeWindow":result.append(h)
            return True
        user.EnumWindows(cb,0);return result
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-Closed16-",ignore_cleanup_errors=True) as root:
            home=Path(root)/"AerisPrototype";home.mkdir()
            db=sqlite3.connect(home/"library.sqlite",timeout=6)
            tabs=[tab("/pin",pinned=True),tab("/keep"),tab("/a",group="Research"),tab("/b",group="Research")]
            with db:
                db.executescript("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);INSERT INTO workspace_settings VALUES('spaces',1),('spaces.commandNumbers',1),('tabs.undoReopens',1)")
                db.executescript("CREATE TABLE recently_closed_windows(id INTEGER PRIMARY KEY,slot INTEGER NOT NULL,profile INTEGER NOT NULL,space INTEGER NOT NULL,closed INTEGER NOT NULL,state TEXT NOT NULL,claimed INTEGER NOT NULL DEFAULT 0); INSERT INTO recently_closed_windows VALUES(100,2,1,1,1,'{}',0)")
                db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
                for slot,rows,active,split in [(1,tabs,2,[2,3]),(2,[tab("/window-a"),tab("/window-b")],1,[0,1])]:
                    db.execute("INSERT INTO session VALUES(?,?)",(slot,json.dumps(dict(tabs=rows,active=active,split=split,split_ratio=.64))))
            env=dict(os.environ,LOCALAPPDATA=root)
            one=subprocess.Popen([exe],env=env)
            try:
                h1=wait(lambda:next(iter(windows(one.pid,"AerisPrototypeWindow")),None),"original window")
                wait(lambda:hits["/a"] and hits["/b"],"initial split")
                assert db.execute("SELECT count(*) FROM recently_closed_windows").fetchone()[0]==0
                menu(one.pid,h1,165);open_close(one.pid);pick(one.pid,h1,"Close tab group")
                wait(lambda:hits["/keep"],"group closed")
                menu(one.pid,h1,102);pick(one.pid,h1,"Recently closed");pick(one.pid,h1,"Closed group · Research")
                wait(lambda:hits["/a"]>=2 and hits["/b"]>=2,"both reopened group partners")
                menu(one.pid,h1,102);open_close(one.pid);pick(one.pid,h1,"Close other unpinned tabs")
                time.sleep(.25)
                menu(one.pid,h1,102);pick(one.pid,h1,"Recently closed");pick(one.pid,h1,"2 closed tabs")
                time.sleep(.4)
                def bounds(hwnd):
                    r=(ctypes.c_long*4)()
                    assert user.GetWindowRect(hwnd,ctypes.byref(r))
                    return tuple(r)
                private=subprocess.Popen([exe,"--private","--open",origin+"/private"],env=env)
                try:
                    hp=wait(lambda:next(iter(windows(private.pid,"AerisPrototypeWindow")),None),"private window")
                    wait(lambda:hits["/private"],"private fixture opened")
                    user.PostMessageW(hp,0x10,0,0);assert private.wait(12)==0
                finally:
                    if private.poll() is None:private.terminate();private.wait()
                assert db.execute("SELECT count(*) FROM recently_closed_windows").fetchone()[0]==0
                with db:
                    db.execute("INSERT INTO spaces VALUES(3,1,'Isolated',NULL)")
                    db.execute("INSERT INTO isolated_spaces VALUES(3)")
                    db.execute("INSERT INTO window_decks VALUES(2,3,?)",[json.dumps(dict(tabs=[tab("/isolated")],active=0))])
                isolated=subprocess.Popen([exe,"--profile-space","3"],env=env)
                try:
                    hi=wait(lambda:next(iter(windows(isolated.pid,"AerisPrototypeWindow")),None),"isolated window")
                    wait(lambda:hits["/isolated"],"isolated fixture opened")
                    user.PostMessageW(hi,0x10,0,0);assert isolated.wait(12)==0
                finally:
                    if isolated.poll() is None:isolated.terminate();isolated.wait()
                assert db.execute("SELECT count(*) FROM recently_closed_windows").fetchone()[0]==0
                with db:
                    db.execute("INSERT INTO spaces VALUES(4,1,'Parked',NULL)")
                    db.execute("INSERT INTO window_decks VALUES(2,4,?)",[json.dumps(dict(tabs=[tab("/parked")],active=0))])
                    db.execute("INSERT OR REPLACE INTO session VALUES(2,?)",[json.dumps(dict(tabs=[tab("/window-a"),tab("/window-b")],active=1,split=[0,1],split_ratio=.64))])
                two=subprocess.Popen([exe],env=env)
                try:
                    h2=wait(lambda:next(iter(windows(two.pid,"AerisPrototypeWindow")),None),"second window")
                    wait(lambda:hits["/window-a"] and hits["/window-b"],"second split")
                    command(h2,"3",(0x11,0xa2),lambda:hits["/parked"]>=1)
                    command(h2,"1",(0x11,0xa2),lambda: db.execute("SELECT space FROM recent_space WHERE profile=1").fetchone()==(1,))
                    assert user.SetWindowPos(h2,0,140,115,995,690,0x14)
                    frame=bounds(h2)
                    # Close a regular tab while the second window is still open.
                    menu(one.pid,h1,165);pick(one.pid,h1,"Close tab")
                    time.sleep(.35)
                    user.PostMessageW(h2,0x10,0,0);assert two.wait(12)==0
                finally:
                    if two.poll() is None:two.terminate();two.wait()
                wait(lambda:db.execute("SELECT count(*) FROM recently_closed_windows").fetchone()[0]==1,"archived second window")
                # Remove the ordinary per-slot saved deck. The reopened window must use its own archive.
                with db:db.execute("DELETE FROM window_decks WHERE space=4")
                archived=json.loads(db.execute("SELECT state FROM recently_closed_windows").fetchone()[0])
                assert archived['parked']['4']['tabs'][0]['url']==origin+"/parked" and '3' not in archived['parked']
                deadline=time.monotonic()+.6
                command(h1,"Z",(0x11,0xa2),lambda:time.monotonic()>deadline)
                assert db.execute("SELECT count(*) FROM recently_closed_windows WHERE claimed=0").fetchone()[0]==1
                assert len(all_windows())==1
                # Reactivate the surviving window in this isolated desktop before sending the shortcut.
                menu(one.pid,h1,102)
                user.PostMessageW(h1,0x1f,0,0)
                wait(lambda:not windows(one.pid,"#32768"),"context menu dismissed")
                command(h1,"T",(0x10,0x11,0xa0,0xa2),lambda:db.execute("SELECT count(*) FROM recently_closed_windows WHERE claimed=0").fetchone()[0]==0)
                try:wait(lambda:hits["/window-a"]>=2 and hits["/window-b"]>=2,"restored window loaded both pages")
                except AssertionError:
                    details=db.execute("SELECT id,slot,profile,space,closed,claimed,json_extract(state,'$.tabs[0].url') FROM recently_closed_windows").fetchall()
                    raise AssertionError((details,dict(hits),all_windows(),h1))
                wait(lambda:db.execute("SELECT count(*) FROM recently_closed_windows").fetchone()[0]==0,"window archive consumed")
                other=wait(lambda:next((h for h in all_windows() if h!=h1),None),"reopened native window")
                wait(lambda:bounds(other)==frame,"window placement restored")
                command(other,"3",(0x11,0xa2),lambda:hits["/parked"]>=2)
                menu(one.pid,h1,102);pick(one.pid,h1,"Recently closed");pick(one.pid,h1,"/a")
                time.sleep(.35)
                menu(one.pid,h1,102);user.PostMessageW(h1,0x1f,0,0)
                wait(lambda:not windows(one.pid,"#32768"),"selected outside the group")
                user.PostMessageW(other,0x10,0,0)
                wait(lambda:not user.IsWindow(other),"restored window closed")
                time.sleep(.3)
                user.PostMessageW(h1,0x10,0,0);assert one.wait(12)==0
                state=json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                assert [r['url'] for r in state['tabs']]==[r['url'] for r in tabs],state['tabs']
                assert [r.get('group') for r in state['tabs']]==[None,None,'Research','Research']
                assert state['active']==1 and state['split']==[2,3] and state['tabs'][0]['pinned'],state
                assert abs(state['split_ratio']-.64)<.001
                assert db.execute("SELECT count(*) FROM recently_closed_windows").fetchone()[0]==0
            finally:
                if one.poll() is None:one.terminate();one.wait()
                db.close()
    finally:server.shutdown();server.server_close()
    return {"stale_window_archive_cleared_after_crash":True,"ctrl_z_does_not_reopen_a_newer_closed_window":True,"parked_space_restored_from_window_archive":True,"private_and_isolated_windows_excluded":True,"reopened_window_bounds_restored":True,"native_recently_closed_group_entry":True,"batch_restores_original_order_group_and_split":True,"close_other_tabs_preserves_pin_and_focus":True,"newer_window_restored_by_shortcut_in_separate_process":True,"reopened_window_preserves_two_pane_session":True,"archive_cleared_on_last_window_close":True}
if __name__=="__main__":print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))
