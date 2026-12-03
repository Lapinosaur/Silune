"""Exercise Windows tab placement, focus, numbered Spaces and quit confirmation."""
import ctypes
from verify_link_preview import windows
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Lock, Thread
from urllib.parse import urlsplit
import time

user=ctypes.windll.user32
user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
visible_page=""
last_sample = ("", 0.0)
sample_lock = Lock()

class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        global visible_page, last_sample
        self.send_response(200);self.send_header("Cache-Control","no-store");self.end_headers()
        if self.path.startswith("/seen/"):
            sample=urlsplit(self.path)
            name=sample.path[6:]
            at=int(sample.query)
            with sample_lock:
                if at > last_sample[1]:
                    if last_sample[0] == name:
                        visible_page=name
                    last_sample=(name,at)
        else:
            self.wfile.write(b"""<title>Workspace</title><script>
            setInterval(()=>{if(!document.hidden)fetch('/seen'+location.pathname+'?'+Date.now())},120)
            </script>""")
    def log_message(self,*args):
        pass

def wait(probe,label,timeout=10):
    until=time.monotonic()+timeout
    while time.monotonic()<until:
        value=probe()
        if value:return value
        time.sleep(.06)
    raise AssertionError(f"{label}, active page was {visible_page}")

def window(pid,name):
    found=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def visit(hwnd,_):
        owner=wintypes.DWORD();user.GetWindowThreadProcessId(hwnd,ctypes.byref(owner))
        cls=ctypes.create_unicode_buffer(64);user.GetClassNameW(hwnd,cls,len(cls))
        if owner.value==pid and cls.value==name:found.append(hwnd)
        return True
    user.EnumWindows(visit,0)
    return found[0] if found else None

def click(hwnd,x,y):
    scale=user.GetDpiForWindow(hwnd)/96
    point=round(y*scale)<<16|round(x*scale)
    user.PostMessageW(hwnd,0x201,1,point)
    user.PostMessageW(hwnd,0x202,0,point)

def modified(hwnd,action,waited,alt=False,release_when=None):
    source=ctypes.windll.kernel32.GetCurrentThreadId()
    owner=user.GetWindowThreadProcessId(hwnd,None)
    assert user.AttachThreadInput(source,owner,True)
    old=(ctypes.c_ubyte*256)()
    try:
        assert user.GetKeyboardState(old)
        keys=(ctypes.c_ubyte*256).from_buffer_copy(old)
        keys[0x11]=keys[0xa2]=0x80
        if alt:keys[0x12]=keys[0xa4]=0x80
        assert user.SetKeyboardState(keys)
        action()
        if release_when:
            wait(release_when, "tab switcher shown while Ctrl is held")
            assert user.SetKeyboardState(old)
            user.PostMessageW(hwnd,0x101,0x11,0xc0000001)
        wait(waited,"modified tab command")
    finally:
        user.SetKeyboardState(old);user.AttachThreadInput(source,owner,False)

server=ThreadingHTTPServer(("127.0.0.1",0),Page)
Thread(target=server.serve_forever,daemon=True).start()
base=f"http://127.0.0.1:{server.server_port}/"
try:
    with TemporaryDirectory(prefix="Aeris-Workspace-",ignore_cleanup_errors=True) as root:
        data=Path(root)/"AerisPrototype";data.mkdir()
        db=sqlite3.connect(data/"library.sqlite")
        db.executescript("""
        CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
        CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
        CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
        INSERT INTO spaces VALUES(1,1,'Home',NULL);
        """)
        pairs={"spaces":1,"quit.confirm":1,"tabs.newPlace":1,"tabs.keepWindow":1,"tabs.closeGoesBack":1,
               "tabs.switcherLeavesOutPins":1,"spaces.commandNumbers":1,"pins.commandNewTab":1,"tabs.undoReopens":1}
        db.executemany("INSERT INTO workspace_settings VALUES(?,?)",pairs.items())
        initial={"tabs":[{"url":base+"pin","pinned":True}]+[{"url":base+x} for x in ["one","two","three"]],"active":1}
        other={"tabs":[{"url":base+"work-one"},{"url":base+"work-two"}],"active":1}
        db.execute("INSERT INTO session VALUES(1,?)",[json.dumps(initial)])
        db.execute("INSERT INTO spaces VALUES(2,1,'Work',?)",[json.dumps(other)]);db.commit()
        app=subprocess.Popen([Path(sys.argv[1]).resolve()],env=dict(os.environ,LOCALAPPDATA=root))
        try:
            hwnd=wait(lambda:window(app.pid,"AerisPrototypeWindow"),"browser window")
            wait(lambda:visible_page=="one","initial selection")
            click(hwnd,73,134);wait(lambda:visible_page=="two","second tab")
            click(hwnd,73,102);wait(lambda:visible_page=="one","return to first tab")
            click(hwnd,73,164);wait(lambda:visible_page=="three","third tab")
            click(hwnd,210,164);wait(lambda:visible_page=="one","recently used tab restored")
            modified(hwnd,lambda:user.SendMessageW(hwnd,0x100,ord("Z"),1),lambda:visible_page=="three")
            click(hwnd,210,164);wait(lambda:visible_page=="one","return after undoing the close")
            modified(hwnd,lambda:click(hwnd,28,67),lambda:visible_page=="pin")
            host=user.FindWindowExW(hwnd,0,"AerisPageHost",None)
            assert host and user.IsWindowVisible(host)
            modified(hwnd,lambda:user.PostMessageW(hwnd,0x100,9,1),lambda:visible_page=="one",
                     release_when=lambda:not user.IsWindowVisible(host))
            modified(hwnd,lambda:user.PostMessageW(hwnd,0x100,ord('2'),1),lambda:visible_page=="work-two")
            modified(hwnd,lambda:user.PostMessageW(hwnd,0x100,ord('1'),1),lambda:visible_page=="work-one",True)
            modified(hwnd,lambda:user.PostMessageW(hwnd,0x100,0xbc,1),lambda:user.IsWindowVisible(user.GetDlgItem(hwnd,380)))
            for operation in ["export-json","import-json","export-html","import-html","import-arc"]:
                control={"export-json":"ExportSpaces","import-json":"ImportSpaces","export-html":"ExportHtml","import-html":"ImportHtml","import-arc":"ImportSpaces"}[operation]
                source=Path(__file__).resolve().parents[2]/'src/setting_controls.rs'
                general=source.read_text(encoding='utf8').split('Page::General => &[',1)[1].split('],',1)[0]
                rows=[line.strip().rstrip(',') for line in general.splitlines() if line.strip()]
                row=rows.index(f'Workspace(W::{control})')
                exporting=operation.startswith("export")
                bundle=Path(root)/("Exported Spaces.html" if operation.endswith("html") else "Exported Spaces.json")
                if operation=="import-arc":
                    arc=Path(root)/"Packages/TheBrowserCompany.Arc_fixture/LocalCache/Local/Arc"
                    (arc/"User Data").mkdir(parents=True)
                    (arc/"User Data/Local State").write_text(json.dumps({"profile":{"info_cache":{"Profile 7":{"name":"  Studio  "}}}}),encoding="utf8")
                    bundle=arc/"StorableSidebar.json"
                    arc_pin={"id":"page","data":{"tab":{"savedURL":base+"arc","savedTitle":"Imported page"}}}
                    arc_folder={"id":"folder","title":"Reference","childrenIds":["page"],"data":{"list":{}}}
                    custom={"title":"Imported custom space","profile":{"custom":{"_0":{"directoryBasename":"Profile 7"}}}}
                    fixture={"spaces":["custom",custom,"space",{"title":"Imported Arc space","containerIDs":["pinned","pins"]}],
                        "items":[{"id":"pins","childrenIds":["folder"]},arc_folder,arc_pin]}
                    bundle.write_text(json.dumps({"sidebar":{"containers":[fixture]}}),encoding="utf8")
                click(hwnd,600,142+row*48+24)
                picker=wait(lambda:window(app.pid,"#32770"),"Spaces file dialog")
                def file_text(child):
                    text=ctypes.create_unicode_buffer(1200)
                    user.SendMessageW(child,0x0d,len(text),text)
                    return text.value
                def file_edit():
                    handles=[]
                    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
                    def inspect(child,_):
                        name=ctypes.create_unicode_buffer(64)
                        user.GetClassNameW(child,name,len(name))
                        if name.value.casefold()=="edit" and user.IsWindowVisible(child):
                            if (exporting and file_text(child) in ("Search Spaces","Search Spaces.json","Search Spaces.html")) or user.GetDlgCtrlID(child) in (1001,1148):
                                handles.append(child)
                        return True
                    user.EnumChildWindows(picker,inspect,0)
                    return handles[-1] if handles else None
                filename=wait(file_edit,"filename field")
                if operation=="import-arc":
                    try: wait(lambda:"StorableSidebar" in file_text(filename),"installed Arc sidebar preselected")
                    except AssertionError as error: raise AssertionError((file_text(filename),bundle, bundle.is_file())) from error
                else:
                    user.SendMessageW(filename,0xb1,0,-1)
                    user.SendMessageW(filename,0xc2,1,str(bundle))
                    assert file_text(filename)==str(bundle)
                user.PostMessageW(filename,0x100,0x0d,1)
                wait(lambda:not user.IsWindow(picker),"file dialog accepted")
                if operation=="export-json":
                    wait(bundle.is_file,"export buffer written")
                    exported=json.loads(bundle.read_text(encoding="utf8"))
                    assert exported["format"]=="search-spaces"
                    assert len(exported["profiles"][0]["spaces"])==2
                elif operation=="import-arc":
                    wait(lambda:db.execute("SELECT count(*) FROM spaces WHERE name='Imported Arc space'").fetchone()[0]==1,"Arc space imported")
                    assert db.execute("SELECT profile FROM spaces WHERE name='Imported Arc space'").fetchone()==(1,)
                    named=db.execute("SELECT p.id,p.name FROM spaces s JOIN profiles p ON p.id=s.profile WHERE s.name='Imported custom space'").fetchone()
                    assert named and named[0]!=1 and named[1]=="Studio"
                    # The completed Arc import leaves its optional setup control focused.
                    user.PostMessageW(hwnd,0x100,13,1)
                    wait(lambda:db.execute("SELECT count(*) FROM arc_preset").fetchone()[0]==1,"apply from the Arc import offer")
                    user.PostMessageW(hwnd,0x100,13,1)
                    wait(lambda:db.execute("SELECT count(*) FROM arc_preset").fetchone()[0]==0,"undo from the same control")
                    assert db.execute("SELECT json_extract(e.attributes,'$.folder') FROM pins p JOIN pin_exchange e ON e.pin=p.id WHERE p.home=?",[base+"arc"]).fetchone()==("folder",)
                elif operation=="import-json":
                    wait(lambda:db.execute("SELECT count(*) FROM spaces").fetchone()[0]==4,"reimported both spaces")
                elif operation=="export-html":
                    wait(bundle.is_file,"HTML written")
                    assert "NETSCAPE-Bookmark-file-1" in bundle.read_text(encoding="utf8") and "<H3>Open Tabs</H3>" in bundle.read_text(encoding="utf8")
                else:
                    confirmation=wait(lambda:next((h for h in windows(app.pid,"#32770") if user.GetDlgItem(h,6)),None),"bookmark import preview")
                    user.PostMessageW(confirmation,0x111,6,0)
                    wait(lambda:db.execute("SELECT COUNT(*) FROM bookmark_locations WHERE url LIKE ?",[base+"%"]).fetchone()[0]>=3,"HTML was imported with folder locations")
            request_quit=lambda:user.PostMessageW(hwnd,0x100,ord("Q"),1)
            quit_dialog=lambda:window(app.pid,"#32770")
            modified(hwnd,request_quit,quit_dialog)
            dialog=wait(quit_dialog,"quit confirmation")
            user.PostMessageW(dialog,0x111,2,0)
            wait(lambda:not window(app.pid,"#32770"),"close cancelled")
            assert app.poll() is None
            modified(hwnd,request_quit,quit_dialog)
            dialog=wait(quit_dialog,"quit confirmed")
            user.PostMessageW(dialog,0x111,1,0)
            assert app.wait(timeout=10)==0
            deck=json.loads(db.execute("SELECT deck FROM spaces WHERE id=1").fetchone()[0])
            tab_order=[(tab['url'],bool(tab.get('pinned'))) for tab in deck['tabs']]
            expected=[(base+'pin',True),(base+'pin',False),(base+'one',False),(base+'two',False)]
            assert tab_order==expected,f"Expected pin, loose copy, one, two. Observed {tab_order!r}"
        finally:
            if app.poll() is None:app.terminate();app.wait()
            db.close()
        for keep in [True,False]:
            folder=Path(root)/("keep" if keep else "close")
            store=folder/"AerisPrototype";store.mkdir(parents=True)
            db=sqlite3.connect(store/"library.sqlite")
            db.execute("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
            # Exercise the last empty tab after first-run onboarding has finished.
            db.executescript("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1);")
            db.execute("INSERT INTO workspace_settings VALUES('tabs.keepWindow',?)",[int(keep)])
            db.commit();db.close()
            app=subprocess.Popen([Path(sys.argv[1]).resolve()],env=dict(os.environ,LOCALAPPDATA=str(folder)))
            try:
                hwnd=wait(lambda:window(app.pid,"AerisPrototypeWindow"),"empty window")
                def visible_edit():
                    if app.poll() is not None:
                        raise AssertionError(f"Fresh-profile window exited with {app.returncode} before its address input appeared (keep={keep})")
                    child=0
                    while True:
                        child=user.FindWindowExW(hwnd,child,"Edit",None)
                        if not child:return False
                        if user.IsWindowVisible(child):return True
                # The top-level HWND exists before the fresh WebView2 profile is initialized.
                wait(visible_edit,f"fresh-profile new tab address input (keep={keep})",timeout=30)
                click(hwnd,210,65)
                if keep:
                    time.sleep(.5);assert app.poll() is None
                    user.PostMessageW(hwnd,0x10,0,0)
                assert app.wait(timeout=10)==0
            finally:
                if app.poll() is None:app.terminate();app.wait()
        folder=Path(root)/"routing"
        store=folder/"AerisPrototype";store.mkdir(parents=True)
        db=sqlite3.connect(store/"library.sqlite")
        db.executescript("""
        CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
        INSERT INTO workspace_settings VALUES('spaces.links',1),('newtab.floating',1);
        CREATE TABLE space_routes(host TEXT PRIMARY KEY,space INTEGER NOT NULL);
        INSERT INTO space_routes VALUES('127.0.0.1',2);
        CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
        INSERT INTO spaces VALUES(1,1,'Home',NULL),(2,1,'Work',NULL);
        """);db.commit()
        app=subprocess.Popen([Path(sys.argv[1]).resolve(),"--open",base+"route"],env=dict(os.environ,LOCALAPPDATA=str(folder)))
        try:
            hwnd=wait(lambda:window(app.pid,"AerisPrototypeWindow"),"routed window")
            wait(lambda:visible_page=="route","external link opened")
            veil=user.FindWindowExW(hwnd,None,"AerisOmniboxVeil",None)
            modified(hwnd,lambda:user.PostMessageW(hwnd,0x100,ord('T'),1),lambda:user.IsWindowVisible(veil))
            # Close the floating field without committing: no tab is created.
            user.PostMessageW(veil,0x201,1,20<<16|20);user.PostMessageW(veil,0x202,0,20<<16|20)
            wait(lambda:not user.IsWindowVisible(veil),"floating field cancelled")
            user.PostMessageW(hwnd,0x10,0,0);assert app.wait(timeout=10)==0
            session=json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
            assert session["space"]==2 and [t["url"] for t in session["tabs"]].count(base+"route")==1
            assert [t["url"] for t in session["tabs"]]==[base+"route"]
        finally:
            if app.poll() is None:app.terminate();app.wait()
            db.close()
        folder=Path(root)/"profiles"
        store=folder/"AerisPrototype";store.mkdir(parents=True)
        db=sqlite3.connect(store/"library.sqlite")
        db.executescript("""
        CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
        INSERT INTO workspace_settings VALUES('profiles.oneWindow',1),('spaces.buttons',1);
        CREATE TABLE profiles(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
        INSERT INTO profiles VALUES(1,'Personal'),(2,'Work');
        CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
        CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
        """)
        first_space={"tabs":[{"url":base+"home-profile"}],"active":0}
        second_space={"tabs":[{"url":base+"isolated-profile"}],"active":0}
        db.executemany("INSERT INTO spaces VALUES(?,?,?,?)",[(1,1,"Home",json.dumps(first_space)),(2,2,"Work",json.dumps(second_space))])
        db.execute("INSERT INTO session VALUES(1,?)",[json.dumps(first_space)])
        db.commit()
        app=subprocess.Popen([Path(sys.argv[1]).resolve()],env=dict(os.environ,LOCALAPPDATA=str(folder)))
        try:
            hwnd=wait(lambda:window(app.pid,"AerisPrototypeWindow"),"profile window")
            wait(lambda:visible_page=="home-profile","first profile")
            rc=wintypes.RECT()
            assert user.GetClientRect(hwnd,ctypes.byref(rc))
            scale=user.GetDpiForWindow(hwnd)/96
            # Space buttons show the current profile's Spaces. Switch sign-in
            # stores through the Profile menu on the footer.
            click(hwnd,205,rc.bottom/scale-26)
            from verify_profile_clearing import menu as choose_menu
            choose_menu(app.pid,hwnd,"Work")
            wait(lambda:visible_page=="isolated-profile","profile menu opens Work")
            user.PostMessageW(hwnd,0x10,0,0);assert app.wait(timeout=10)==0
            assert json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])["space"]==2
            # Start another process at a named profile, even when session restoration points elsewhere.
            visible_page=""
            db.execute("UPDATE session SET state=? WHERE id=1",[json.dumps(first_space)])
            db.execute("UPDATE workspace_settings SET value=0 WHERE key='profiles.oneWindow'");db.commit()
            app=subprocess.Popen([Path(sys.argv[1]).resolve(),"--profile-space","2"],env=dict(os.environ,LOCALAPPDATA=str(folder)))
            hwnd=wait(lambda:window(app.pid,"AerisPrototypeWindow"),"separate profile process")
            wait(lambda:visible_page=="isolated-profile","separate process selected profile")
            user.PostMessageW(hwnd,0x10,0,0);assert app.wait(timeout=10)==0
        finally:
            if app.poll() is None:app.terminate();app.wait()
            db.close()
        print(json.dumps({"arc_import_offers_setup_and_undo":True,"ctrl_z_reopens_immediately_after_user_close":True,"profile_menu_selects_profile_and_separate_profile_launch":True,"arc_json_native_file_picker_import":True,"installed_arc_sidebar_preselected":True,"arc_custom_profile_name_and_default_routing":True,"workspace_external_route_and_floating_field":True,"spaces_html_and_bookmark_import_native_dialogs":True,"spaces_json_through_native_file_dialogs":True,"workspace_last_empty_tab_honors_keep_window":True,"workspace_close_returns_to_recent_tab":True,"workspace_new_position_and_control_pin":True,
                          "workspace_cycle_skips_pins":True,"workspace_number_keys_swap_spaces_and_tabs":True,
                          "workspace_confirm_quit_can_cancel_and_close":True}))
finally:
    server.shutdown()
