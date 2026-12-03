"""Exercise first-run setup, Windows link activation and the native developer bar."""
import ctypes,json,os,socket,sqlite3,subprocess,sys,tempfile,time,urllib.request
from pathlib import Path
from ctypes import wintypes
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from threading import Thread
from playwright.sync_api import sync_playwright
from verify_link_preview import windows
def wait(fn,label):
    until=time.monotonic()+45
    while time.monotonic()<until:
        value=fn()
        if value:return value
        time.sleep(.08)
    raise AssertionError(label)
def endpoint(port):
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as response:return json.load(response)["webSocketDebuggerUrl"]
    except OSError:return None
def main(exe):
    class Page(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200);self.send_header("Content-Type","text/html");self.end_headers();self.wfile.write(b"<title>Local demo</title><p id=sample style='width:160px;height:60px'>Development fixture</p>")
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(("127.0.0.1",0),Page)
    Thread(target=server.serve_forever,daemon=True).start()
    base=f"http://127.0.0.1:{server.server_port}"
    user=ctypes.windll.user32
    def close(p):
        if p.poll() is not None:return
        for h in windows(p.pid,"AerisPrototypeWindow"):user.PostMessageW(h,0x10,0,0)
        try:p.wait(6)
        except subprocess.TimeoutExpired:p.terminate();p.wait(5)
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp,sync_playwright() as pw:
            processes=[]
            dbfile=Path(tmp)/"AerisPrototype/library.sqlite"
            def launch(*args):
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
                env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
                p=subprocess.Popen([str(exe),*args],env=env);processes.append(p);return p,port
            try:
                p,port=launch()
                b=pw.chromium.connect_over_cdp(wait(lambda:endpoint(port),"welcome debugger"))
                ctx=b.contexts[0]
                def find_welcome():
                    for page in ctx.pages:
                        if page.title()=="Welcome to Silune":return page
                page=wait(find_welcome,"welcome document")
                for heading in ["Bring your bookmarks","Where should tabs go?","Open links in Silune","Ready to browse"]:
                    page.get_by_role("button",name="Continue").press("Enter")
                    page.get_by_role("heading",name=heading).wait_for()
                page.get_by_role("button",name="Finish").press("Enter")
                page.wait_for_function("document.title!=='Welcome to Silune'")
                with sqlite3.connect(dbfile) as db:assert db.execute("SELECT value FROM desktop_settings WHERE key='welcome_complete'").fetchone()==(1,)
                close(p)
                with sqlite3.connect(dbfile) as db:
                    db.executemany("INSERT OR REPLACE INTO desktop_settings VALUES(?,1)",[(k,) for k in ("developer_local","external_reuse","external_compact")])
                    db.execute("INSERT INTO element_shapes(profile,host,selector,x,y,w,h) VALUES(1,'127.0.0.1','#sample',12,9,170,60)")
                first,devport=launch("--open",base+"/demo")
                first_hwnd=wait(lambda:next(iter(windows(first.pid,"AerisPrototypeWindow")),None),"compact window")
                bar=wait(lambda:next(iter(windows(first.pid,"AerisLocalDeveloperBar",first_hwnd)),None),"developer controls")
                def address():
                    for edit in windows(first.pid,"Edit",bar):
                        buf=ctypes.create_unicode_buffer(512);user.SendMessageW(edit,0xd,len(buf),buf)
                        if buf.value==base+"/demo":return True
                wait(address,"full local URL")
                devbrowser=pw.chromium.connect_over_cdp(wait(lambda:endpoint(devport),"developer debugger"))
                def fixture_page():
                    return next((tab for tab in devbrowser.contexts[0].pages if tab.url==base+"/demo"),None)
                fixture=wait(fixture_page,"developer page")
                fixture.wait_for_function("getComputedStyle(document.querySelector('#sample')).translate === '12px 9px'")
                assert fixture.locator("#sample").evaluate("e=>getComputedStyle(e).width")=="170px"
                assert fixture.evaluate("getComputedStyle(document.documentElement).scrollBehavior")=="smooth"
                box=wintypes.RECT();user.GetWindowRect(first_hwnd,ctypes.byref(box))
                width=(box.right-box.left)*96/user.GetDpiForWindow(first_hwnd)
                assert width<=700,width
                again,_=launch("--open",base+"/demo");assert again.wait(12)==0
                assert first.poll() is None
                different,_=launch("--open",base+"/other")
                wait(lambda:windows(different.pid,"AerisPrototypeWindow"),"distinct URL gets its own window")
            finally:
                for p in reversed(processes):close(p)
    finally:server.shutdown();server.server_close()
    return dict(first_launch_welcome=True,completed_once=True,compact_external_window=True,same_url_reused=True,different_url_separate=True,local_dev_toolbar_address=True,saved_element_geometry=True,default_html_smooth_scroll=True)
if __name__=="__main__":print(json.dumps(main(Path(sys.argv[1]).resolve())))
