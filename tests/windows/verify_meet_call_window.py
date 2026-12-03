"""Verify the real Google Meet window adapter on an isolated Win32 desktop.
Usage: python verify_meet_call_window.py Silune.exe report.json
Requires Playwright, OpenSSL, and loopback TCP port 443. All hostnames resolve
to loopback inside the disposable browser. No real call, account or clipboard.
"""
import ctypes as c, json, os, socket, subprocess, threading, sys, time, urllib.request
from ctypes import wintypes as w
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
import ssl, hashlib, base64, shutil, sqlite3
from tempfile import TemporaryDirectory
from playwright.sync_api import sync_playwright
here=Path(__file__).resolve().parent
u=c.windll.user32
u.SetWindowPos.argtypes=[w.HWND,w.HWND,c.c_int,c.c_int,c.c_int,c.c_int,w.UINT]
u.CreateDesktopW.restype=w.HANDLE
u.EnumDesktopWindows.argtypes=[w.HANDLE,c.c_void_p,w.LPARAM]
kernel=c.windll.kernel32
class Startup(c.Structure):
    _fields_=[('cb',w.DWORD),('reserved',w.LPWSTR),('desktop',w.LPWSTR),('title',w.LPWSTR),('x',w.DWORD),('y',w.DWORD),('width',w.DWORD),('height',w.DWORD),('cx',w.DWORD),('cy',w.DWORD),('fill',w.DWORD),('flags',w.DWORD),('show',w.WORD),('reserved2',w.WORD),('buf',c.c_void_p),('stdin',w.HANDLE),('stdout',w.HANDLE),('stderr',w.HANDLE)]
class ProcInfo(c.Structure):
    _fields_=[('proc',w.HANDLE),('thread',w.HANDLE),('pid',w.DWORD),('tid',w.DWORD)]
class Child:
    def __init__(self,args,env,desktop):
        info=Startup();info.cb=c.sizeof(info);info.desktop=desktop
        p=ProcInfo();command=c.create_unicode_buffer(subprocess.list2cmdline(args))
        environment=c.create_unicode_buffer(chr(0).join(k+'='+v for k,v in sorted(env.items(),key=lambda kv:kv[0].upper()))+chr(0)*2)
        if not kernel.CreateProcessW(None,command,None,None,False,0x400,environment,None,c.byref(info),c.byref(p)):raise RuntimeError(f'CreateProcess {kernel.GetLastError()}')
        self.handle=p.proc;self.pid=p.pid;kernel.CloseHandle(p.thread)
    def wait(self,sec):
        if kernel.WaitForSingleObject(self.handle,sec*1000)==258:raise subprocess.TimeoutExpired('fixture',sec)
    def terminate(self):kernel.TerminateProcess(self.handle,1)
    def __del__(self):kernel.CloseHandle(self.handle)
def wait(f,label,timeout=10):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        v=f()
        if v:return v
        time.sleep(.05)
    raise RuntimeError(label)
def window(desktop,pid,cls):
    found=[]
    @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
    def cb(hwnd,_):
        owner=w.DWORD();u.GetWindowThreadProcessId(hwnd,c.byref(owner));name=c.create_unicode_buffer(100);u.GetClassNameW(hwnd,name,100)
        if owner.value==pid and name.value==cls and u.IsWindowVisible(hwnd):found.append(hwnd)
        return True
    u.EnumDesktopWindows(desktop,cb,0)
    return next(iter(found),None)
def click_renderer(root):
    found=[]
    @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
    def cb(hwnd,_):
        name=c.create_unicode_buffer(100);u.GetClassNameW(hwnd,name,100)
        if name.value=='Chrome_RenderWidgetHostHWND' and u.IsWindowVisible(hwnd):found.append(hwnd)
        return True
    u.EnumChildWindows(root,cb,0)
    if not found:return False
    h=found[-1];xy=(25<<16)|25
    u.SendMessageW(h,0x201,1,xy);u.SendMessageW(h,0x202,0,xy);return True
def run(executable,case):
    observations=[]
    class Fixture(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path=='/fixture-ready':observations.append(True)
            self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers();self.wfile.write((here/'verify_meet_call_window.html').read_bytes())
        def log_message(self,*args):pass
    certificates=TemporaryDirectory(prefix="Search-synthetic-meet-cert-");pk=Path(certificates.name)
    openssl=shutil.which("openssl") or str(Path(os.environ["ProgramFiles"])/"Git"/"usr"/"bin"/"openssl.exe")
    cert,key=pk/"cert.pem",pk/"key.pem"
    subprocess.run([openssl,"req","-x509","-newkey","rsa:2048","-nodes","-days","1","-subj","/CN=meet.google.com","-addext","subjectAltName=DNS:meet.google.com,DNS:other.example.test","-keyout",str(key),"-out",str(cert)],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    pub=subprocess.check_output([openssl,"x509","-in",str(cert),"-pubkey","-noout"])
    der=subprocess.check_output([openssl,"pkey","-pubin","-outform","DER"],input=pub)
    pin=base64.b64encode(hashlib.sha256(der).digest()).decode()
    ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);ctx.load_cert_chain(cert,key)
    server=ThreadingHTTPServer(("127.0.0.1",443),Fixture);server.socket=ctx.wrap_socket(server.socket,server_side=True)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    desktop_name=f'Search-PiP-fixture-{os.getpid()}'
    desktop=u.CreateDesktopW(desktop_name,None,None,0,0x01ff,None)
    if not desktop:raise RuntimeError('Cannot create isolated Win32 desktop')
    try:
        with TemporaryDirectory(prefix='Search-PiP-fixture-',ignore_cleanup_errors=True) as tmp,sync_playwright() as pw:
            with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
            enabled=case!='disabled'
            origin="https://other.example.test" if case=='other' else "https://meet.google.com"
            data=Path(tmp)/"AerisPrototype";data.mkdir()
            with sqlite3.connect(data/"library.sqlite") as db:
                db.execute("CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)")
                db.execute("INSERT INTO browser_options VALUES('meet_window',?)",(enabled,))
            env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --no-proxy-server --disable-background-networking --host-resolver-rules="MAP * 127.0.0.1" --ignore-certificate-errors-spki-list={pin}')
            url=origin+'/';proc=Child([str(executable),'--open',url],env,desktop_name)
            try:
                def ready():
                    try:return any(target['url']==url for target in json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json/list',timeout=1)))
                    except OSError:return False
                wait(ready,'fixture page',18)
                wait(lambda:bool(observations),'fixture without activation',8)
                browser=pw.chromium.connect_over_cdp(f'http://127.0.0.1:{port}')
                page=browser.contexts[0].pages[0];page.wait_for_url(url)
                main=wait(lambda:window(desktop,proc.pid,'AerisPrototypeWindow'),'fixture main window')
                page.wait_for_function('video.readyState>=2')
                target=origin=="https://meet.google.com" and enabled
                if not target:
                    assert not page.evaluate('Object.hasOwn(documentPictureInPicture,"requestWindow")')
                    assert click_renderer(main)
                    page.wait_for_function("proof.moved || !!proof.error")
                    assert not window(desktop,proc.pid,"AerisSitePopup")
                    native_result = page.evaluate("proof.error || 'opened'")
                    if native_result == "opened":
                        page.evaluate("activeChild.close()")
                        page.wait_for_function("proof.restored && proof.closed")
                    page.get_by_role("button", name="Mute", exact=True).press("Enter")
                    page.wait_for_function("proof.clicks === 1 && proof.trusted")
                    return {"passed":True,"native_method_preserved":True,"native_result":native_result,
                            "inline_controls_usable":True}
                page.wait_for_function('Object.hasOwn(documentPictureInPicture,"requestWindow")')
                assert page.evaluate("proof.deniedWithoutGesture===true"),page.evaluate("proof")
                assert not window(desktop,proc.pid,"AerisSitePopup")
                assert click_renderer(main)
                popup=wait(lambda:window(desktop,proc.pid,'AerisSitePopup'),'native site popup')
                topmost=bool(u.GetWindowLongW(popup,-20)&8)
                assert topmost,"Call window should be topmost without test-side promotion"
                page.wait_for_function('proof.moved && activeChild.document.querySelector("#mute")')
                before=page.evaluate("({state:video.readyState, paused:video.paused, time:video.currentTime})")
                page.wait_for_timeout(350)
                after=page.evaluate("({state:video.readyState, paused:video.paused, time:video.currentTime, stream:video.srcObject===stream})")
                assert click_renderer(popup)
                page.wait_for_function('proof.clicks===1')
                u.PostMessageW(popup,0x10,0,0)
                page.wait_for_function('proof.restored && proof.closed')
                assert click_renderer(main)
                page.wait_for_function('proof.clicks===2')
                result=page.evaluate('proof')
                result.update({'passed':True,'no_gesture_blocked':True,'api_window_cleared':page.evaluate('documentPictureInPicture.window===null'),'native_topmost':topmost,'separate_win32_desktop':True,'media_before':before,'media_after':after})
                return result
            finally:
                main=window(desktop,proc.pid,'AerisPrototypeWindow')
                if main:u.PostMessageW(main,0x10,0,0)
                try:proc.wait(4)
                except subprocess.TimeoutExpired:proc.terminate();proc.wait(3)
    finally:u.CloseDesktop(desktop);server.shutdown();server.server_close();certificates.cleanup()
if __name__=='__main__':
    exe=Path(sys.argv[1]).resolve()
    outcomes={}
    for scenario in ("enabled","disabled","other"):
        try:outcomes[scenario]=run(exe,scenario)
        except Exception as error:
            outcomes[scenario]={"passed":False,"reason":repr(error)}
    Path(sys.argv[2]).write_text(json.dumps(outcomes,indent=2)+chr(10))
    print(outcomes)
    sys.exit(0 if all(case["passed"] for case in outcomes.values()) else 1)
