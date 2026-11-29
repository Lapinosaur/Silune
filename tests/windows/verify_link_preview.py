"""Run local link-gesture and launcher checks with an isolated WebView2 profile."""
import ctypes,json,os,socket,sqlite3,subprocess,sys,tempfile,threading,time,urllib.request
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright

user=ctypes.windll.user32
def wait(fn, label):
    deadline=time.monotonic()+18
    while time.monotonic()<deadline:
        value=fn()
        if value:return value
        time.sleep(.06)
    raise AssertionError(label)

def windows(pid,cls,parent=None):
    result=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def visit(h,_):
        owner=wintypes.DWORD();user.GetWindowThreadProcessId(h,ctypes.byref(owner))
        name=ctypes.create_unicode_buffer(80);user.GetClassNameW(h,name,len(name))
        if owner.value==pid and name.value==cls and user.IsWindowVisible(h):result.append(h)
        return True
    if parent:user.EnumChildWindows(parent,visit,0)
    else:user.EnumWindows(visit,0)
    return result
def run(exe):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            dest="/split" if self.path=="/child" else "/child"
            html=f"""<!doctype html><title>{self.path}</title><body><a id=dest href={dest}>Read more</a></body>"""
            self.send_response(200);self.send_header("Content-Type","text/html");self.end_headers();self.wfile.write(html.encode())
        def log_message(self,*_): pass
    server=ThreadingHTTPServer(("127.0.0.1",0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
    base=f"http://127.0.0.1:{server.server_port}"
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-Gestures-",ignore_cleanup_errors=True) as tmp:
            data=Path(tmp)/"AerisPrototype";data.mkdir()
            with sqlite3.connect(data/"library.sqlite") as db:
                db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
                db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"active":0,"tabs":[{"url":base+"/start"}],"peek_link":True,"alt_split":True,"peek_stays":True})])
                db.execute("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                db.execute("INSERT INTO desktop_settings VALUES('launcher_enabled',1)")
            db.close()
            env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
            proc=subprocess.Popen([str(exe)],env=env)
            try:
                hwnd=wait(lambda:next(iter(windows(proc.pid,"AerisPrototypeWindow")),None),"main window")
                def endpoint():
                    try:
                        with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as resp:return json.load(resp)["webSocketDebuggerUrl"]
                    except OSError:return None
                with sync_playwright() as play:
                    browser=play.chromium.connect_over_cdp(wait(endpoint,"fixture debugger"))
                    ctx=browser.contexts[0]
                    def page(url):
                        pages=ctx.pages
                        if pages:pages[0].wait_for_timeout(50)
                        return next((p for p in ctx.pages if p.url==url),None)
                    original=wait(lambda:page(base+"/start"),"start document")
                    original.wait_for_function("!!window[Symbol.for('aeris.pageInput')]?.peek")
                    original.locator("#dest").click(modifiers=["Shift"])
                    overlay=wait(lambda:next(iter(windows(proc.pid,"AerisLinkPeek",hwnd)),None),"native Peek")
                    child=wait(lambda:page(base+"/child"),"preview document")
                    user.PostMessageW(hwnd,0x100,0x1b,1)
                    wait(lambda:not windows(proc.pid,"AerisLinkPeek",hwnd),"Escape dismisses Peek")
                    assert original.url==base+"/start"
                    original.locator("#dest").click(modifiers=["Shift"])
                    overlay=wait(lambda:next(iter(windows(proc.pid,"AerisLinkPeek",hwnd)),None),"second Peek")
                    live=wait(lambda:page(base+"/child"),"second preview")
                    live.evaluate("window.previewState = 42")
                    user.PostMessageW(overlay,0x111,1,0)
                    wait(lambda:not windows(proc.pid,"AerisLinkPeek",hwnd),"keep preview")
                    promoted=wait(lambda:page(base+"/child"),"promoted tab")
                    assert promoted.evaluate("window.previewState") == 42
                    promoted.wait_for_function("!!window[Symbol.for('aeris.pageInput')]?.split")
                    promoted.locator("#dest").click(modifiers=["Alt"])
                    wait(lambda:page(base+"/split"),"Alt-click opens a split page")
                    user.PostMessageW(hwnd,0x10,0,0)
                    proc.wait(10)
                with sqlite3.connect(data/"library.sqlite") as db:
                    state=json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
                    assert sum(t["url"]==base+"/child" for t in state["tabs"])==1
                    assert any(t["url"]==base+"/start" for t in state["tabs"])
                    assert [state["tabs"][i]["url"] for i in state["split"]]==[base+"/child",base+"/split"]
            finally:
                if proc.poll() is None:
                    for h in windows(proc.pid,"AerisPrototypeWindow"):user.PostMessageW(h,0x10,0,0)
                    try:proc.wait(5)
                    except subprocess.TimeoutExpired:proc.terminate();proc.wait()
    finally:server.shutdown();server.server_close()
    return dict(shift_click_native_preview=True,escape_preserves_original=True,promote_preview_to_tab=True,alt_click_split_keeps_both_tabs=True)
if __name__=="__main__":print(json.dumps(run(Path(sys.argv[1]).resolve())))
