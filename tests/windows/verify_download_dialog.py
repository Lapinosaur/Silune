"""Choose and cancel download destinations in isolated native Windows sessions."""
import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
import tempfile,threading,sqlite3,subprocess,os,sys,time,json,uuid
from verify_browser_privacy import close_window
u=ctypes.windll.user32
def poll(fn,limit=20):
    deadline=time.monotonic()+limit
    while time.monotonic()<deadline:
        v=fn()
        if v:return v
        time.sleep(.08)
    raise AssertionError('Timed out waiting for '+fn.__name__)
def dialog(pid):
    found=[]
    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
    def visit(h,_):
        owner=wintypes.DWORD();u.GetWindowThreadProcessId(h,ctypes.byref(owner))
        cls=ctypes.create_unicode_buffer(64);u.GetClassNameW(h,cls,len(cls))
        if owner.value==pid and cls.value=='#32770' and u.IsWindowVisible(h):found.append(h)
        return True
    u.EnumWindows(visit,0)
    return next(iter(found),None)
def run(exe):
    payload=b'Windows Settings download verification'
    suggested="Aeris-test-"+uuid.uuid4().hex+".txt"
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            if self.path=='/file':
                self.send_header('Content-Disposition','attachment; filename='+suggested)
                self.send_header('Content-Type','application/octet-stream')
                body=payload
            else:
                self.send_header('Content-Type','text/html')
                body=b'''<title>Download fixture</title><script>addEventListener('load',()=>setTimeout(()=>location.href='/file',200))</script>'''
            self.end_headers();self.wfile.write(body)
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler);threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        for cancel in (True,False):
            with tempfile.TemporaryDirectory(prefix='Aeris-download-',ignore_cleanup_errors=True) as tmp:
                folder=Path(tmp)/'AerisPrototype';folder.mkdir()
                with sqlite3.connect(folder/'library.sqlite') as db:
                    db.execute('CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)')
                    db.execute('INSERT INTO session VALUES(1,?)',[json.dumps({'ask_download':True,'tabs':[{'url':f'http://127.0.0.1:{server.server_port}/'}]})])
                db.close()
                proc=subprocess.Popen([str(exe)],env=dict(os.environ,LOCALAPPDATA=tmp))
                try:
                    h=poll(lambda:dialog(proc.pid))
                    target=Path(tmp)/'chosen.txt'
                    if not cancel:
                        edits=[]
                        @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
                        def inspect(child,_):
                            name=ctypes.create_unicode_buffer(32)
                            u.GetClassNameW(child,name,len(name))
                            text=ctypes.create_unicode_buffer(512)
                            if name.value=="Edit":u.SendMessageW(child,0x0d,len(text),text)
                            if name.value=="Edit" and u.IsWindowVisible(child) and text.value in (suggested,Path(suggested).stem):
                                edits.append(child)
                            return True
                        def find_edit():
                            u.EnumChildWindows(h,inspect,0)
                            return next(iter(edits),None)
                        field=poll(find_edit)
                        u.SendMessageW(field,0xb1,0,-1)
                        u.SendMessageW(field,0xc2,1,str(target))
                        actual=ctypes.create_unicode_buffer(1024);u.SendMessageW(field,0x0d,len(actual),actual)
                        assert actual.value==str(target),actual.value
                        u.PostMessageW(field,0x100,0x0d,1)
                    if cancel:u.PostMessageW(h,0x111,2,0)
                    poll(lambda:not dialog(proc.pid))
                    if cancel:assert not target.exists()
                    else:poll(lambda:target.is_file() and target.read_bytes()==payload)
                finally:close_window(proc)
    finally:server.shutdown();server.server_close()
    return {'download_save_dialog':True,'chosen_file_matches_payload':True,'cancel_closes_dialog':True}

if __name__=='__main__':print(json.dumps(run(Path(sys.argv[1]).resolve())))
