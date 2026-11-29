"""Exercise a clicked mail link from an isolated private profile and inspect the ordinary draft tab."""
import ctypes, json, os, socket, sqlite3, subprocess, sys, tempfile, threading, urllib.request
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright
from verify_link_preview import wait, windows, user

def regular_windows(image):
    result=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def visit(hwnd,_):
        cls=ctypes.create_unicode_buffer(100); user.GetClassNameW(hwnd,cls,100)
        title=ctypes.create_unicode_buffer(200);user.GetWindowTextW(hwnd,title,200)
        if cls.value!="AerisPrototypeWindow" or "Private" in title.value:return True
        pid=wintypes.DWORD();user.GetWindowThreadProcessId(hwnd,ctypes.byref(pid))
        kernel=ctypes.windll.kernel32
        kernel.OpenProcess.restype=wintypes.HANDLE
        handle=kernel.OpenProcess(0x1000,False,pid.value)
        if handle:
            path=ctypes.create_unicode_buffer(32768);n=wintypes.DWORD(len(path))
            try:
                if kernel.QueryFullProcessImageNameW(wintypes.HANDLE(handle),0,path,ctypes.byref(n)) and Path(path.value)==image:result.append(hwnd)
            finally:kernel.CloseHandle(wintypes.HANDLE(handle))
        return True
    user.EnumWindows(visit,0)
    return result

def run(exe):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            data=b'<title>Private draft source</title><a href="mailto:reader%2Bfixture@example.test?subject=One%20line&amp;body=Two%0Alines">Compose</a>'
            self.send_response(200);self.send_header("Content-Type","text/html");self.end_headers();self.wfile.write(data)
        def log_message(self,*args):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-Mail-",ignore_cleanup_errors=True) as tmp:
            dbfile=Path(tmp)/'AerisPrototype'/'library.sqlite'
            seed=subprocess.Popen([str(exe)],env=dict(os.environ,LOCALAPPDATA=tmp))
            try:
                h=wait(lambda:next(iter(windows(seed.pid,"AerisPrototypeWindow")),None),"disposable first run")
                user.PostMessageW(h,0x10,0,0);seed.wait(12)
            finally:
                if seed.poll() is None:seed.terminate();seed.wait()
            with sqlite3.connect(dbfile) as db:
                db.execute("INSERT OR REPLACE INTO desktop_settings VALUES('mail_provider',1)")
            with socket.socket() as sock:
                sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
            env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --host-resolver-rules="MAP mail.google.com 127.0.0.1"')
            app=subprocess.Popen([str(exe),'--private'],env=env)
            try:
                hwnd=wait(lambda:next(iter(windows(app.pid,"AerisPrototypeWindow")),None),"private window")
                def endpoint():
                    try:
                        with urllib.request.urlopen(f'http://127.0.0.1:{port}/json/version',timeout=1) as response:return json.load(response)['webSocketDebuggerUrl']
                    except OSError:return None
                with sync_playwright() as pw:
                    browser=pw.chromium.connect_over_cdp(wait(endpoint,"private controller"))
                    context=browser.contexts[0]
                    if not context.pages:context.wait_for_event("page")
                    page=context.pages[0];base=f'http://127.0.0.1:{server.server_port}/private-source'
                    page.goto(base);page.get_by_text('Compose').click(no_wait_after=True)
                    ordinary=wait(lambda:next(iter(regular_windows(exe)),None),"regular window for the draft")
                    assert page.url==base and all('mail.google.com' not in p.url for p in context.pages)
                    pid=wintypes.DWORD();user.GetWindowThreadProcessId(ordinary,ctypes.byref(pid))
                    from win32com.client import GetObject
                    wmi=GetObject(r"winmgmts:root/cimv2")
                    cmd=next(iter(wmi.ExecQuery(f"SELECT CommandLine FROM Win32_Process WHERE ProcessId={pid.value}"))).CommandLine
                    expected="https://mail.google.com/mail/?view=cm&fs=1&to=reader%2Bfixture%40example.test&su=One%20line&body=Two%0Alines"
                    assert "--open-full" in cmd and expected in cmd and base not in cmd
                    user.PostMessageW(ordinary,0x10,0,0)
                    wait(lambda:not regular_windows(exe),"ordinary window closed")
                    with sqlite3.connect(dbfile) as db:
                        assert all(base not in row[0] for row in db.execute('SELECT state FROM session'))
                    user.PostMessageW(hwnd,0x10,0,0)
                    assert app.wait(12)==0
            finally:
                for h in regular_windows(exe):user.PostMessageW(h,0x10,0,0)
                if app.poll() is None:app.terminate();app.wait()
    finally:server.shutdown();server.server_close()
    return {"clicked_mail_opens_regular_window":True,"private_source_stays_private":True,"compose_draft_preserves_fields":True}
if __name__=="__main__":print(json.dumps(run(Path(sys.argv[1]).resolve())))
