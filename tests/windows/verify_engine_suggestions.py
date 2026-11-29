"""Native search-suggestion UI test. Only two engine endpoints change in the isolated build."""
import ctypes as c, json, os, shutil, sqlite3, subprocess, sys, tempfile, threading, time
from ctypes import wintypes as wt
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit,parse_qs
from verify_browser_privacy import close_window
u=c.windll.user32
def wait(f,label):
    end=time.monotonic()+15
    while time.monotonic()<end:
        result=f()
        if result:return result
        time.sleep(.05)
    raise AssertionError(label)
def root(pid):
    found=[]
    @c.WINFUNCTYPE(wt.BOOL,wt.HWND,wt.LPARAM)
    def visit(h,_):
        owner=wt.DWORD();u.GetWindowThreadProcessId(h,c.byref(owner));s=c.create_unicode_buffer(80);u.GetClassNameW(h,s,80)
        if owner.value==pid and s.value=='AerisPrototypeWindow':found.append(h)
        return True
    u.EnumWindows(visit,0);return next(iter(found),None)
def editor(h):
    edit=0
    while True:
        edit=u.FindWindowExW(h,edit,'Edit',None)
        if not edit:return None
        if u.IsWindowVisible(edit):return edit
def edit_field(hwnd):
    if editor(hwnd):return editor(hwnd)
    thread=u.GetWindowThreadProcessId(hwnd,None);caller=c.windll.kernel32.GetCurrentThreadId()
    assert u.AttachThreadInput(caller,thread,True)
    old=(c.c_ubyte*256)();u.GetKeyboardState(old)
    try:
        keys=(c.c_ubyte*256).from_buffer_copy(old);keys[17]=keys[0xa2]=128;u.SetKeyboardState(keys)
        u.SetForegroundWindow(hwnd)
        for _ in range(12):
            u.SetKeyboardState(keys)
            u.PostMessageW(hwnd,0x100,76,1)
            for _ in range(12):
                edit=editor(hwnd)
                if edit:return edit
                time.sleep(.05)
        raise AssertionError('address editor')
    finally:u.SetKeyboardState(old);u.AttachThreadInput(caller,thread,False)
def type_text(edit,value):
    u.SendMessageW(edit,0xb1,0,-1)
    for letter in value:u.SendMessageW(edit,0x102,ord(letter),1)
def build(source,root,base):
    checkout=root/'source';checkout.mkdir()
    for name in ('src','.cargo','Cargo.lock','Cargo.toml','build.rs','assets','web','tsconfig.json'):
        path=source/name;dest=checkout/name
        if path.is_dir():shutil.copytree(path,dest)
        else:shutil.copy2(path,dest)
    for file,old,new in [('engine_suggestions.rs','https://suggestqueries.google.com/complete/search?client=firefox&q=',base+'/suggest?q='),('preferences.rs','https://www.google.com/search?q=',base+'/search?q=')]:
        p=checkout/'src'/file;text=p.read_text(encoding='utf-8-sig');assert text.count(old)==1;p.write_text(text.replace(old,new),encoding='utf-8')
    target=Path(os.environ.get('AERIS_FIXTURE_TARGET',root/'target'))
    subprocess.run(['cargo','build','--locked','--target-dir',str(target)],check=True,cwd=checkout,env=dict(os.environ,SILUNE_TSC_PATH=str(source/"node_modules/typescript/bin/tsc")))
    return target/'x86_64-pc-windows-msvc'/'debug'/'silune.exe'
def run(source):
    visits=[]
    class Fixture(BaseHTTPRequestHandler):
        def do_GET(self):
            url=urlsplit(self.path);term=parse_qs(url.query).get('q',[''])[0];visits.append((url.path,term))
            if url.path=='/suggest':body=json.dumps([term,[term,term+' one',term+' two',term+' ONE']]).encode()
            else:body=b'<html><title>Search fixture</title><body>Synthetic test page</body></html>'
            self.send_response(200);self.send_header('Content-Type','application/json' if url.path=='/suggest' else 'text/html');self.send_header('Content-Length',str(len(body)));self.end_headers();self.wfile.write(body)
        def log_message(self,*_):pass
    s=ThreadingHTTPServer(('127.0.0.1',0),Fixture);threading.Thread(target=s.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix='Search-suggest-',ignore_cleanup_errors=True) as td:
            work=Path(td);base=f'http://127.0.0.1:{s.server_port}';exe=build(source,work,base);result={}
            for label,enabled,top,private in [('pick',1,0,False),('first',1,1,False),('opted_out',0,0,False),('private',1,0,True)]:
                profile=work/label;data=profile/'AerisPrototype';data.mkdir(parents=True)
                db=sqlite3.connect(data/'library.sqlite');db.execute('CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)');db.executemany('INSERT INTO browser_options VALUES(?,?)',[('suggest',enabled),('top_suggestion',top)]);db.commit();db.close()
                visits.clear();args=[str(exe)]+(['--private'] if private else [])+['--open',base+'/']
                proc=subprocess.Popen(args,env=dict(os.environ,LOCALAPPDATA=str(profile)))
                try:
                    wait(lambda:('/', '') in visits,'initial page');h=wait(lambda:root(proc.pid),'window');ed=edit_field(h)
                    type_text(ed,'garden birds')
                    if not enabled or private:
                        time.sleep(.7);assert not any(p=='/suggest' for p,_ in visits),(label,visits)
                        result[label]=True;continue
                    wait(lambda:('/suggest','garden birds') in visits,'suggestion request')
                    box=u.GetDlgItem(h,445);wait(lambda:u.IsWindowVisible(box),'native suggestion list')
                    assert u.SendMessageW(box,0x18b,0,0)==2
                    if label=='pick':
                        type_text(ed,'private@example.org');time.sleep(.5)
                        assert not any('private' in term for _,term in visits),visits
                        type_text(ed,'garden birds');wait(lambda:u.IsWindowVisible(box),'second list')
                        u.SendMessageW(ed,0x100,0x28,1);u.SendMessageW(ed,0x100,0x28,1)
                    u.PostMessageW(ed,0x100,13,1)
                    expected='garden birds two' if label=='pick' else 'garden birds one'
                    wait(lambda:('/search',expected) in visits,'selected suggestion')
                    result[label]=True
                finally:close_window(proc)
            return result
    finally:s.shutdown()
if __name__=='__main__':
    tests=run(Path(sys.argv[1]).resolve());Path(sys.argv[2]).write_text(json.dumps(tests,indent=2)+'\n');print(tests)
