"""Exercise two packaged Windows processes against a disposable profile."""
import ctypes
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time
import threading

redirect = threading.Event()
scroll_reader = threading.Event()
branch = threading.Event()
observations = {}
private_samples = []
first_visit = True
class LocalPage(BaseHTTPRequestHandler):
    def do_GET(self):
        global first_visit
        self.send_response(200)
        self.send_header("Content-Type","text/html")
        self.end_headers()
        if self.path == "/private-fixture":
            self.wfile.write(b"""<script>(async()=>{
            const clean=!document.cookie.includes('privateFixture=') && !localStorage.privateFixture;
            document.cookie='privateFixture=yes;max-age=600;path=/';localStorage.privateFixture='yes';
            await fetch('/private-result?clean='+clean+'&written='+(localStorage.privateFixture==='yes'&&document.cookie.includes('privateFixture=yes')));
            })()</script>""")
            return
        if self.path.startswith("/private-result?"):
            private_samples.append(self.path)
            return
        if self.path == "/signal":
            self.wfile.write(b"go" if redirect.is_set() else b"wait")
            return
        if self.path == "/scroll-command":
            self.wfile.write(b"go" if scroll_reader.is_set() else b"wait")
            return
        if self.path == "/branch-command":
            self.wfile.write(b"go" if branch.is_set() else b"wait")
            return
        if self.path.startswith("/sample?"):
            from urllib.parse import parse_qs
            obs=parse_qs(self.path.split("?",1)[1])
            observations[obs["reader"][0]]=(obs["path"][0],int(obs["y"][0]))
            return
        self.wfile.write(b"<title>Windows sync test</title><body style='height:6000px'>")
        self.wfile.write(b"""<script>setInterval(async()=>{
          if(document.visibilityState!=='visible') return;
          const reader=sessionStorage.getItem('original')?'original':'peer';
          if(reader==='original' && location.pathname==='/chapter' && !window.moved &&
             await (await fetch('/scroll-command',{cache:'no-store'})).text()==='go'){
              window.moved=true;scrollTo({top:1510,behavior:'instant'});
          }
          if(reader==='peer' && location.pathname==='/alpha' &&
             await (await fetch('/branch-command',{cache:'no-store'})).text()==='go'){
              location.assign('/appendix'); return;
          }
          await fetch('/sample?'+new URLSearchParams({reader,path:location.pathname,y:Math.round(scrollY)}),{cache:'no-store'});
        },200)</script>""")
        if self.path == "/prologue" and first_visit:
            self.wfile.write(b"<script>sessionStorage.original='1';setTimeout(()=>location.assign('/alpha'),650)</script>")
        if self.path == "/alpha" and first_visit:
            first_visit = False
            self.wfile.write(b"<script>setInterval(async()=>{if(!sessionStorage.redirected && await (await fetch('/signal',{cache:'no-store'})).text()==='go') {sessionStorage.redirected='1';location.assign('/chapter')}},300)</script>")
    def log_message(self,*args):
        pass
server = ThreadingHTTPServer(("127.0.0.1",0), LocalPage)
threading.Thread(target=server.serve_forever,daemon=True).start()
base = f"http://127.0.0.1:{server.server_port}"

exe = Path(sys.argv[1]).resolve()
profile = tempfile.TemporaryDirectory(prefix="Aeris-Windows-Test-",ignore_cleanup_errors=True)
root = Path(profile.name)
data = root / "AerisPrototype"
data.mkdir()
db = sqlite3.connect(data / "library.sqlite")
db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
def state(tabs,active=0):
    return json.dumps({"space": 1, "tabs": tabs, "active": active})
db.executemany("INSERT INTO session VALUES(?,?)", [
    (1, state([{"url": "aeris://bookmarks"},{"url":base+"/prologue","group":"Reading"}],1)),
    (2, state([{"url": "aeris://history"}, {"url": "aeris://bookmarks", "pinned": True},{"url":base+"/beta"}]))
])
db.commit()
temp = root/"Temp"
temp.mkdir()
env = dict(os.environ, LOCALAPPDATA=str(root), TEMP=str(temp), TMP=str(temp))
processes = []
def launch(*args):
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = 0
    process = subprocess.Popen([exe,*args], env=env, startupinfo=startup)
    processes.append(process)
    return process
def hwnd_for(process):
    user = ctypes.windll.user32
    result=[]
    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def window(hwnd, _):
        pid = ctypes.c_ulong()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        cls = ctypes.create_unicode_buffer(128)
        user.GetClassNameW(hwnd, cls, len(cls))
        if pid.value == process.pid and cls.value == "AerisPrototypeWindow":
            result.append(hwnd)
        return True
    user.EnumWindows(window, 0)
    return result[0]

def click(process,x,y):
    hwnd=hwnd_for(process)
    user=ctypes.windll.user32
    scale=user.GetDpiForWindow(hwnd)/96
    point=(round(y*scale)<<16)|round(x*scale)
    assert user.PostMessageW(hwnd,0x201,1,point)
    assert user.PostMessageW(hwnd,0x202,0,point)

def wait_for(predicate,reason):
    until=time.monotonic()+16
    while time.monotonic()<until:
        if predicate(): return
        time.sleep(.15)
    raise AssertionError(f"{reason}: {observations}")

def close(process):
    ctypes.windll.user32.PostMessageW(hwnd_for(process),0x10,0,0)
    assert process.wait(timeout=15) == 0
try:
    first = launch()
    wait_for(lambda: not first_visit,"first window loaded its initial history")
    second = launch()
    until = time.monotonic() + 15
    while time.monotonic() < until:
        if db.execute("SELECT COUNT(*) FROM pins").fetchone()[0] == 1:
            break
        time.sleep(.2)
    time.sleep(2)
    db.execute("UPDATE tab_sharing SET enabled=1,epoch=epoch+1")
    db.commit()
    until = time.monotonic()+15
    while time.monotonic()<until:
        if db.execute("SELECT COUNT(*) FROM shared_tabs").fetchone()[0] == 2: break
        time.sleep(.2)
    time.sleep(2)
    redirect.set()
    until=time.monotonic()+10
    while time.monotonic()<until:
        if db.execute("SELECT COUNT(*) FROM shared_tabs WHERE url=?",[base+"/chapter"]).fetchone()[0]: break
        time.sleep(.2)
    time.sleep(2)
    wait_for(lambda: observations.get("original",("",))[0]=="/chapter","original chapter visible")
    scroll_reader.set()
    wait_for(lambda: db.execute("SELECT COUNT(*) FROM shared_visits WHERE url=? AND y=1510",[base+"/chapter"]).fetchone()[0],"captured reading position")
    # Loose tabs follow the shared order; the Reading group also contributes a header.
    shared_order=[r[0] for r in db.execute("SELECT t.url FROM shared_tabs t JOIN twin_rows r ON r.twin=t.id ORDER BY r.position,t.id")]
    click(second,72,163 if shared_order.index(base+"/chapter")<shared_order.index(base+"/beta") else 195)
    wait_for(lambda: observations.get("peer")==("/chapter",1510),"reading position handed off")
    for x,path in ((105,"/alpha"),(105,"/prologue"),(134,"/alpha"),(134,"/chapter")):
        click(second,x,24)
        wait_for(lambda: observations.get("peer",("",))[0]==path,"peer navigation to "+path)
    wait_for(lambda: observations.get("peer")==("/chapter",1510),"reading position after history traversal")
    click(second,105,24)
    wait_for(lambda: observations.get("peer",("",))[0]=="/alpha","back before branching")
    branch.set()
    wait_for(lambda: observations.get("original",("",))[0]=="/appendix","new branch in the first window")
    click(first,134,24)
    time.sleep(1)
    close(first)
    close(second)
    saved_sessions = list(db.execute("SELECT id,state FROM session ORDER BY id"))
    for n in range(2):
        private = launch("--private","--open",base+"/private-fixture")
        wait_for(lambda: len(private_samples)>n,"private WebView2 fixture")
        close(private)
    one, two = [json.loads(r[0]) for r in db.execute("SELECT state FROM session ORDER BY id")]
    def pins(window):
        return [t["pin_id"] for t in window["tabs"] if t.get("pinned")]
    report = {
        "private_states_isolated": private_samples == ["/private-result?clean=true&written=true"]*2,
        "private_sessions_left_regular_library_unchanged": saved_sessions==list(db.execute("SELECT id,state FROM session ORDER BY id")) and db.execute("SELECT count(*) FROM entries WHERE url LIKE '%/private-fixture'").fetchone()[0]==0,
        "private_directory_cleanup": not any(temp.glob("Aeris-Private-*")),
        "remote_pin_appeared_in_open_window": bool(pins(one)) and pins(one) == pins(two),
        "independent_tabs_preserved": one["tabs"][0]["url"] == "aeris://bookmarks" and two["tabs"][0]["url"] == "aeris://history",
        "window_decks_persisted": db.execute("SELECT COUNT(*) FROM window_decks WHERE window=2 AND space=1").fetchone()[0] == 1,
        "reading_position_restored_in_second_webview": True,
        "back_and_forward_across_pre_sharing_history": True,
        "new_navigation_replaced_forward_branch": observations["original"][0] == "/appendix" and db.execute("SELECT count(*) FROM shared_visits WHERE url=?",[base+"/chapter"]).fetchone()[0]==0,
        "tabs_groups_and_navigation_synced_in_both_windows": all(
            {(t["url"],t.get("group")) for t in w["tabs"] if t["url"].startswith(base)} == {(base+"/appendix","Reading"),(base+"/beta",None)}
            for w in (one,two)),
    }
    print(json.dumps(report))
    assert all(report.values())
finally:
    for proc in processes:
        if proc.poll() is None:
            close(proc)
    db.close()
    server.shutdown()
    profile.cleanup()
