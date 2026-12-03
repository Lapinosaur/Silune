"""Exercise document fullscreen, separate controller hosting, and physical Escape handling."""
import ctypes as c,json,os,socket,sqlite3,subprocess,sys,threading,time,urllib.request
from ctypes import wintypes as w
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from playwright.sync_api import sync_playwright
from verify_engine_suggestions import root,wait
from verify_browser_privacy import close_window
u=c.windll.user32
def foreground(h):
    current=c.windll.kernel32.GetCurrentThreadId();winthread=u.GetWindowThreadProcessId(u.GetForegroundWindow(),None)
    attached=bool(u.AttachThreadInput(current,winthread,True)) if winthread!=current else False
    try:u.BringWindowToTop(h);u.SetForegroundWindow(h)
    finally:
        if attached:u.AttachThreadInput(current,winthread,False)
    return u.GetForegroundWindow()==h
def rectangle(h):
    r=w.RECT();u.GetWindowRect(h,c.byref(r));return [r.left,r.top,r.right,r.bottom]
def monitors():
    result = []
    @c.WINFUNCTYPE(w.BOOL, w.HANDLE, w.HDC, c.POINTER(w.RECT), w.LPARAM)
    def visit(_monitor, _dc, bounds, _):
        rect = bounds.contents
        result.append([rect.left, rect.top, rect.right, rect.bottom])
        return True
    assert u.EnumDisplayMonitors(None, None, visit, 0)
    return sorted(result, key=lambda bounds: (bounds[0] != 0 or bounds[1] != 0, bounds))

def position_window(hwnd, bounds):
    left, top, right, bottom = bounds
    width, height = min(1000, right-left-60), min(680, bottom-top-60)
    x, y = left+(right-left-width)//2, top+(bottom-top-height)//2
    assert u.SetWindowPos(hwnd, 0, x, y, width, height, 0x14)
    return wait(lambda: rectangle(hwnd) if rectangle(hwnd)[:2]==[x,y] else None, 'window on requested monitor')

def run(exe, verify_displays=False):
    u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
    displays = monitors() if verify_displays else []
    if verify_displays and len(displays) < 2:
        raise RuntimeError("The multi-display verification requires two attached monitors.")
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers()
            self.wfile.write(b'''<video id="movie" muted autoplay playsinline></video>
            <button style="position:fixed;inset:0" onclick="movie.requestFullscreen()">Play fullscreen</button>
            <script>const c=document.createElement("canvas"); c.width=64; c.height=64;
            const brush=c.getContext("2d"); setInterval(()=>{brush.fillStyle=Date.now()%2?"green":"blue";brush.fillRect(0,0,64,64)},80);
            movie.srcObject=c.captureStream(10);</script>''')
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);threading.Thread(target=server.serve_forever,daemon=True).start()
    result={}
    try:
        for separate,twice in [(False,False),(True,True)]:
            with TemporaryDirectory(prefix='Search-fullscreen-',ignore_cleanup_errors=True) as tmp, sync_playwright() as pw:
                data=Path(tmp)/'AerisPrototype';data.mkdir()
                db=sqlite3.connect(data/'library.sqlite');db.execute('CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)');db.executemany('INSERT INTO browser_options VALUES(?,?)',[('separate_fullscreen',separate),('escape_twice',twice)]);db.commit();db.close()
                with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
                url=f'http://localhost:{server.server_port}/';proc=subprocess.Popen([str(exe),'--open',url],env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port} --remote-debugging-address=127.0.0.1'))
                try:
                    def ready():
                        try:return any(v['url']==url for v in json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json/list',timeout=1)))
                        except OSError:return False
                    wait(ready,'target');h=wait(lambda:root(proc.pid),'main window')
                    if verify_displays:
                        owner_display = displays[1 if separate else 0]
                        position_window(h, owner_display)
                    base=rectangle(h);browser=pw.chromium.connect_over_cdp(f'http://127.0.0.1:{port}');page=browser.contexts[0].pages[0]
                    page.wait_for_url(url);wait(lambda:foreground(h),'test window foreground');session=browser.contexts[0].new_cdp_session(page)
                    page.wait_for_timeout(1000)
                    session.send('Emulation.setFocusEmulationEnabled',{'enabled':False})
                    marker = page.evaluate("window.fullscreenTestValue = crypto.randomUUID()")
                    hits=[]
                    @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
                    def child(win,_):
                        name=c.create_unicode_buffer(100);u.GetClassNameW(win,name,100)
                        if u.IsWindowVisible(win):hits.append((name.value,win))
                        return True
                    u.EnumChildWindows(h,child,0)
                    target=next((win for name,win in hits if name=='Chrome_RenderWidgetHostHWND'),None)
                    if target:
                        pos= (50<<16)|50
                        u.SendMessageW(target,0x201,1,pos);u.SendMessageW(target,0x202,0,pos)
                    else:page.click('button')
                    page.wait_for_timeout(300)
                    if separate:
                        player=wait(lambda:u.FindWindowW('AerisFullscreenPlayer',None),'separate player')
                        assert base==rectangle(h) and u.IsWindowVisible(h)
                    else:
                        player=h;wait(lambda:rectangle(h)!=base,'fullscreen geometry')
                    assert page.evaluate("document.fullscreenElement === movie && movie.readyState >= 2 && !movie.paused")
                    if verify_displays:
                        wait(lambda: rectangle(player)==owner_display, "fullscreen covers the owner's monitor")
                        if separate:
                            base = position_window(h, displays[0])
                            wait(lambda:foreground(h), 'browser active on other display')
                            u.PostMessageW(h,0x100,27,1)
                            page.wait_for_timeout(250)
                            assert page.evaluate('!!document.fullscreenElement') and rectangle(player)==owner_display
                            wait(lambda:foreground(player), 'fullscreen player regained foreground')
                        else:
                            assert u.GetForegroundWindow()==h
                    u.PostMessageW(player,0x100,27,1)
                    if twice:
                        wait(lambda:u.FindWindowW('STATIC','Press Esc again to leave full screen'),'first-escape hint')
                        assert page.evaluate('!!document.fullscreenElement')
                        u.PostMessageW(player,0x100,27,1)
                    page.wait_for_function('!document.fullscreenElement')
                    if separate:wait(lambda:not u.IsWindow(player),'player closed')
                    wait(lambda:rectangle(h)==base,'main geometry restored')
                    assert page.evaluate("window.fullscreenTestValue") == marker
                    assert page.evaluate("movie.srcObject.active && !movie.paused")
                    if verify_displays:
                        wait(lambda: u.GetForegroundWindow()==h, 'restored browser foreground')
                        result['detached_monitor_focus_and_document' if separate else 'primary_monitor_and_document'] = True
                    result['separate_double_escape' if separate else 'same_window_single_escape']=True
                finally:close_window(proc)
        if verify_displays:
            result["display_bounds"] = displays
        return result
    finally:server.shutdown()
if __name__=='__main__':
    result=run(Path(sys.argv[1]).resolve(), "--verify-displays" in sys.argv[3:]);Path(sys.argv[2]).write_text(json.dumps(result,indent=2)+'\n');print(result)
