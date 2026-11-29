"""Check on-device feature gates using synthetic tabs and a virtual WebAuthn authenticator."""
from ctypes import wintypes as wt
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
import ctypes as c, json, os, socket, sqlite3, subprocess, sys, threading, time, urllib.request
from playwright.sync_api import sync_playwright
from verify_browser_privacy import close_window
from verify_engine_suggestions import edit_field,root,wait
def run(exe):
    class H(BaseHTTPRequestHandler):
        def do_GET(self):
            payload=b"""<!doctype html><meta charset=utf-8><button>Play fixture</button><video muted controls></video><script>
            const v=document.querySelector('video');document.querySelector('button').onclick=async()=>{
            const canvas=document.createElement('canvas');canvas.width=200;canvas.height=100;
            const ctx=canvas.getContext('2d');setInterval(()=>{ctx.fillStyle='blue';ctx.fillRect(0,0,200,100);ctx.fillText(Date.now(),10,20)},50);
            v.srcObject=canvas.captureStream(20);await v.play();};
            v.addEventListener('enterpictureinpicture',()=>document.title='Fixture floating');
            </script>"""
            self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers();self.wfile.write(payload)
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),H);threading.Thread(target=server.serve_forever,daemon=True).start()
    result={}
    try:
        for enabled in [True,False]:
            with TemporaryDirectory(prefix='Search-pip-passkeys-',ignore_cleanup_errors=True) as tmp, sync_playwright() as pw:
                dbdir=Path(tmp)/'AerisPrototype';dbdir.mkdir()
                db=sqlite3.connect(dbdir/'library.sqlite');db.execute('CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)');db.executemany('INSERT INTO browser_options VALUES(?,?)',[('passkeys',enabled),('auto_float',enabled)]);db.execute("CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL)");db.execute("INSERT INTO visual_preferences VALUES('float.style',1)");db.commit();db.close()
                with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
                base=f'http://localhost:{server.server_port}/'
                proc=subprocess.Popen([str(exe),'--open',base],env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port} --remote-debugging-address=127.0.0.1'))
                try:
                    def ready():
                        try:return any(v['url']==base for v in json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json/list',timeout=1)))
                        except OSError:return False
                    wait(ready,'target')
                    browser=pw.chromium.connect_over_cdp(f'http://127.0.0.1:{port}')
                    page=browser.contexts[0].pages[0];page.wait_for_url(base)
                    session=browser.contexts[0].new_cdp_session(page)
                    session.send('WebAuthn.enable')
                    options=dict(protocol='ctap2',transport='internal',hasResidentKey=True,hasUserVerification=True,isUserVerified=True,automaticPresenceSimulation=True)
                    auth=session.send('WebAuthn.addVirtualAuthenticator',{'options':options})['authenticatorId']
                    report=page.evaluate("""async () => {const signal=AbortSignal.timeout(3000);const challenge=new Uint8Array(32);
                    let registered=false;try {registered=!!await navigator.credentials.create({publicKey:{challenge,rp:{name:'Fixture'},user:{id:new Uint8Array([11,12]),name:'fixture',displayName:'Fixture'},pubKeyCredParams:[{type:'public-key',alg:-7}],timeout:2500},signal})}catch(e){}
                    return {api:typeof PublicKeyCredential,registered};}""")
                    assert report['registered']==enabled and (report['api']=='function')==enabled,(report,enabled)
                    count=len(session.send('WebAuthn.getCredentials',{'authenticatorId':auth})['credentials'])
                    assert count==int(enabled)
                    result['passkeys_on' if enabled else 'passkeys_off']=report
                    page.click('button');page.wait_for_function('v.readyState>=2 && !v.paused')
                    hwnd=wait(lambda:root(proc.pid),'window');edit=edit_field(hwnd);u=c.windll.user32
                    u.SendMessageW(edit,0xc,0,c.c_wchar_p('New tab'));u.PostMessageW(edit,0x100,13,1)
                    if enabled:page.wait_for_function("document.title==='Fixture floating'",timeout=7000)
                    else:page.wait_for_timeout(900)
                    assert bool(page.evaluate('document.pictureInPictureElement !== null'))==enabled
                    result['float_on' if enabled else 'float_off']=True
                finally:close_window(proc)
        return result
    finally:server.shutdown()
if __name__=='__main__':
    checks=run(Path(sys.argv[1]).resolve());Path(sys.argv[2]).write_text(json.dumps(checks,indent=2)+'\n');print(checks)
