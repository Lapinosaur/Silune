"""Use a synthetic HTTPS login and a disposable encrypted vault. No personal credentials."""
import base64,ctypes,hashlib,json,os,shutil,socket,sqlite3,ssl,subprocess,sys,tempfile,threading,time
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright
import win32crypt
from verify_browser_privacy import close_window
from verify_windows_setup import endpoint,wait
from verify_engine_suggestions import root
def run(exe):
    u=ctypes.windll.user32
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        path=Path(tmp);data=path/'AerisPrototype';data.mkdir()
        openssl=shutil.which('openssl') or str(Path(os.environ['ProgramFiles'])/'Git/usr/bin/openssl.exe')
        cert=path/'cert.pem';key=path/'key.pem'
        subprocess.run([openssl,'req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=localhost','-keyout',str(key),'-out',str(cert)],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        pub=subprocess.check_output([openssl,'x509','-in',str(cert),'-pubkey','-noout']);der=subprocess.check_output([openssl,'pkey','-pubin','-outform','DER'],input=pub)
        spki=base64.b64encode(hashlib.sha256(der).digest()).decode()
        class Handler(BaseHTTPRequestHandler):
            def do_GET(self):
                self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers()
                self.wfile.write(b'<title>Test account</title><form><input id=username autocomplete=username><input id=pass type=password></form>')
            def log_message(self,*_):pass
        tls=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);tls.load_cert_chain(cert,key)
        server=ThreadingHTTPServer(('127.0.0.1',0),Handler);server.socket=tls.wrap_socket(server.socket,server_side=True)
        threading.Thread(target=server.serve_forever,daemon=True).start()
        with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
        site=f'https://127.0.0.1:{server.server_port}';label='test-user';password='synthetic-value-15'
        entropy=json.dumps([1,site,label],separators=(',',':')).encode()
        blob=win32crypt.CryptProtectData(password.encode(),'Fixture',entropy,None,None,1)
        with sqlite3.connect(data/'library.sqlite') as db:
            db.execute('CREATE TABLE vault_accounts(profile INTEGER,origin TEXT,username TEXT,secret BLOB,PRIMARY KEY(profile,origin,username))')
            db.execute('INSERT INTO vault_accounts VALUES(?,?,?,?)',(1,site,label,blob))
        proc=None
        try:
            proc=subprocess.Popen([str(exe),'--open',site+'/'],env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--ignore-certificate-errors-spki-list={spki} --remote-debugging-port={port} --remote-debugging-address=127.0.0.1'))
            with sync_playwright() as pw:
                b=pw.chromium.connect_over_cdp(wait(lambda:endpoint(port),'debugger'))
                ctx=b.contexts[0]
                def tab():
                    pages=ctx.pages
                    if pages:pages[0].wait_for_timeout(80)
                    else:b.new_browser_cdp_session().detach()
                    return next((p for p in ctx.pages if p.url==site+'/'),None)
                page=wait(tab,'HTTPS fixture');page.locator('#pass').wait_for()
                hwnd=wait(lambda:root(proc.pid),'browser window')
                thread=u.GetWindowThreadProcessId(hwnd,None);caller=ctypes.windll.kernel32.GetCurrentThreadId()
                assert u.AttachThreadInput(caller,thread,True)
                old=(ctypes.c_ubyte*256)()
                try:
                    u.GetKeyboardState(old);keys=(ctypes.c_ubyte*256).from_buffer_copy(old)
                    for k in [16,17,18,0xa0,0xa2,0xa4]:keys[k]=128
                    for _ in range(8):
                        u.SetKeyboardState(keys);u.PostMessageW(hwnd,0x100,0x46,1);page.wait_for_timeout(250)
                        if page.locator('#pass').input_value()==password:break
                    assert page.locator('#pass').input_value()==password
                    assert page.locator('#username').input_value()==label
                    page.evaluate("document.querySelector('form').action='https://elsewhere.invalid/';document.querySelector('#pass').value='';document.querySelector('#username').value=''")
                    u.SetKeyboardState(keys);u.PostMessageW(hwnd,0x100,0x46,1);page.wait_for_timeout(450)
                    assert page.locator('#pass').input_value()=='' and page.locator('#username').input_value()==''
                finally:u.SetKeyboardState(old);u.AttachThreadInput(caller,thread,False)
        finally:
            if proc:close_window(proc)
            server.shutdown();server.server_close()
    return {'synthetic_dpapi_account_filled_on_approved_https_origin':True,'cross_origin_form_refused':True}
if __name__=='__main__':print(json.dumps(run(Path(sys.argv[1]).resolve())))
