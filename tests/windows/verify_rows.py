"""Verify cross-window names and tab positions using native UI commands on a temporary desktop."""
import ctypes,json,os,sqlite3,subprocess,sys,tempfile,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from verify_link_preview import user,windows,wait

class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200);self.send_header("Content-Type","text/html");self.end_headers()
        self.wfile.write(f"<title>Page {self.path}</title>".encode())
    def log_message(self,*_):pass

def run(exe):
    server=ThreadingHTTPServer(("127.0.0.1",0),Site)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    base=f"http://127.0.0.1:{server.server_port}"
    procs=[]
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-TwinRows-",ignore_cleanup_errors=True) as tmp:
            root=Path(tmp)/"AerisPrototype";root.mkdir()
            db=sqlite3.connect(root/"library.sqlite",timeout=5)
            with db:
                db.executescript("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);CREATE TABLE tab_sharing(id INTEGER PRIMARY KEY,enabled INTEGER,epoch INTEGER);INSERT INTO tab_sharing VALUES(1,1,1);CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER);INSERT INTO workspace_settings VALUES('tabs.clickRenames',1)")
                for slot,urls in [(1,['aeris://bookmarks',base+'/a',base+'/b',base+'/c']),(2,['aeris://history'])]:
                    db.execute("INSERT INTO session VALUES(?,?)",[slot,json.dumps({'tabs':[{'url':u} for u in urls],'active':0})])
            def launched():
                p=subprocess.Popen([exe],env=dict(os.environ,LOCALAPPDATA=tmp));procs.append(p)
                return p,wait(lambda:next(iter(windows(p.pid,"AerisPrototypeWindow")),None),"browser window")
            first=launched()
            def metadata():
                try:return db.execute("SELECT t.url,r.name FROM twin_rows r JOIN shared_tabs t ON t.id=r.twin ORDER BY r.position,t.id").fetchall()
                except sqlite3.Error:return []
            wait(lambda:len(metadata())==3,"shared tab metadata created");second=launched()
            def point(hwnd,row):
                scale=user.GetDpiForWindow(hwnd)/96
                return (round((65+32*row)*scale)<<16)|round(72*scale)
            def menu(owner,row):
                p,h=owner
                next_click=0
                def opened():
                    nonlocal next_click
                    popup=next(iter(windows(p.pid,"#32768")),None)
                    if not popup and time.monotonic()>=next_click:
                        user.PostMessageW(h,0x205,0,point(h,row))
                        next_click=time.monotonic()+0.5
                    return popup
                return wait(opened,"tab actions row "+str(row))
            def rename(owner,row,value,expected=None):
                p,h=owner;menu(owner,row)
                user.PostMessageW(h,0x1f,0,0);wait(lambda:not windows(p.pid,"#32768"),"menu dismissed")
                def find_edit():
                    child=0
                    while True:
                        child=user.FindWindowExW(h,child,"Edit",None)
                        if not child:return None
                        if user.IsWindowVisible(child):return child
                def synchronized_editor():
                    user.SendMessageW(h,0x203,1,point(h,row))
                    edit=find_edit()
                    if not edit:return None
                    current=ctypes.create_unicode_buffer(512)
                    user.SendMessageW(edit,0x0d,len(current),current)
                    if expected is None or current.value==expected:return edit
                    user.SendMessageW(edit,0x100,27,1)
                    return None
                edit=wait(synchronized_editor,"rename input showing "+(expected or "the selected tab"))
                user.SendMessageW(edit,0xc,0,value)
                return lambda:user.SendMessageW(edit,0x100,13,1)
            rename(first,1,"First name")();wait(lambda:(base+"/a","First name") in metadata(),"first explicit rename")
            rename(second,1,"Last name","First name")();wait(lambda:(base+"/a","Last name") in metadata(),"last confirmed rename")
            rename(second,3,"Third tab")()
            popup=menu(first,1);handle=user.SendMessageW(popup,0x1e1,0,0)
            for i in range(user.GetMenuItemCount(handle)):
                label=ctypes.create_unicode_buffer(140);user.GetMenuStringW(handle,i,label,len(label),0x400)
                if label.value=="Move tab later":
                    assert not user.GetMenuState(handle,i,0x400)&3
                    user.SendMessageW(popup,0x1e5,i,0);user.PostMessageW(first[1],0x100,13,1);break
            else:raise AssertionError("No move command")
            expected=[(base+'/b',None),(base+'/a','Last name'),(base+'/c','Third tab')]
            wait(lambda:metadata()==expected,"concurrent reorder and rename retained")
            time.sleep(1.6)
            for p,h in [first,second]:
                user.PostMessageW(h,0x10,0,0);assert p.wait(10)==0
            for index,(raw,) in enumerate(db.execute("SELECT state FROM session ORDER BY id")):
                state=json.loads(raw);rows=state['tabs']
                assert rows[0]['url']==['aeris://bookmarks','aeris://history'][index]
                assert [(t['url'],t['title'] if t.get('named') else None) for t in rows[1:]]==expected,rows
            db.close()
    finally:
        for p in procs:
            if p.poll() is None:p.terminate();p.wait()
        server.shutdown();server.server_close()
    return {"native_rename_propagated":True,"last_confirmed_name_wins_in_two_windows":True,"reorder_and_separate_rename_preserved":True,"both_sessions_keep_shared_order_and_local_internal_page":True}
if __name__=="__main__":print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))
