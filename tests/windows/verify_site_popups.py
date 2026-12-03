"""Verify sized site windows, opener messages, profile storage, and browser policies."""
import ctypes
from ctypes import wintypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import urllib.request

from websocket import create_connection
from verify_meet_call_window import Child, window, wait, click_renderer

user32 = ctypes.windll.user32
class Page:
    """Use the exact WebView2 page-target WebSocket returned by /json/list."""
    def __init__(self, endpoint):
        self.socket = create_connection(endpoint, timeout=5, suppress_origin=True)
        self.sequence = 0

    def send(self, method, params):
        self.sequence += 1
        self.socket.send(json.dumps(dict(id=self.sequence, method=method, params=params)))
        while True:
            reply = json.loads(self.socket.recv())
            if reply.get("id") == self.sequence:
                if "error" in reply:
                    raise RuntimeError(reply["error"])
                return reply["result"]

    def evaluate(self, expression):
        reply = self.send("Runtime.evaluate", dict(expression=expression, returnByValue=True))
        if "exceptionDetails" in reply:
            raise RuntimeError(reply["exceptionDetails"])
        return reply["result"].get("value")

    def wait_for_function(self, expression, timeout=8000):
        wait(lambda:self.evaluate(expression), expression, timeout/1000)

def run(executable):
    visits = []
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            visits.append((self.path, self.headers.get('Cookie'), self.headers.get('Sec-GPC')))
            if self.path == '/opener':
                html = """<title>Opener fixture</title>
<button id="open-site-panel" aria-haspopup="dialog" style="position:fixed;inset:0" onclick="this.disabled=true;window.child=window.open('/child','fixture','width=386,height=266')">Open</button>
<script>window.messages=[];addEventListener('message',e=>{if(e.origin===location.origin)messages.push(e.data)});
window.open('/unrequested','blocked','width=400,height=300');</script>"""
            elif self.path == '/child':
                html = """<title>Child fixture</title><button onclick="Notification.requestPermission().then(v=>document.title=v)">Ask</button>
<script>window.opener?.postMessage({stored:localStorage.getItem('synthetic'),cookie:document.cookie},location.origin);</script>"""
            else: html = '<title>Unexpected request</title>'
            self.send_response(200)
            self.send_header('Content-Type', 'text/html')
            self.end_headers()
            try: self.wfile.write(html.encode())
            except (BrokenPipeError, ConnectionAbortedError, ConnectionResetError): pass
        def log_message(self,*_): pass

    server = ThreadingHTTPServer(('127.0.0.1',0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    base = f'http://localhost:{server.server_port}'
    checks = {}
    desktop_name=f"Search-site-popups-{os.getpid()}"
    desktop=user32.CreateDesktopW(desktop_name,None,None,0,0x01ff,None)
    if not desktop: raise RuntimeError("Could not create isolated test desktop")
    try:
        for label in ('normal', 'isolated_space', 'private', 'disabled'):
            visits.clear()
            with tempfile.TemporaryDirectory(prefix='Search-site-popup-',ignore_cleanup_errors=True) as directory:
                data = Path(directory)/'AerisPrototype'
                data.mkdir()
                with sqlite3.connect(data/'library.sqlite') as db:
                    db.execute('CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)')
                    db.executemany('INSERT INTO browser_options VALUES(?,?)',[('site_popups',label!='disabled'),('notifications',0)])
                    if label=='isolated_space':
                        db.execute('CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)')
                        db.execute('INSERT INTO session VALUES(1,?)',(json.dumps({'space':1,'tabs':[{'url':'about:blank'}]}),))
                        db.execute('CREATE TABLE isolated_spaces(space INTEGER PRIMARY KEY)')
                        db.execute('INSERT INTO isolated_spaces VALUES(1)')
                with socket.socket() as s:
                    s.bind(('127.0.0.1',0))
                    port=s.getsockname()[1]
                env=dict(os.environ,LOCALAPPDATA=directory,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f'--remote-debugging-port={port} --remote-debugging-address=127.0.0.1')
                args=[str(executable)]+(['--private'] if label=='private' else [])+['--open',base+'/opener']
                proc=Child(args,env,desktop_name)
                opener=None
                try:
                    def target():
                        try:
                            with urllib.request.urlopen(f'http://127.0.0.1:{port}/json/list',timeout=1) as response:
                                return next((v['webSocketDebuggerUrl'] for v in json.load(response) if v.get('type')=='page' and v.get('url')==base+'/opener'),None)
                        except OSError: return None
                    opener=Page(wait(target,"opener target URL",15))
                    opener.wait_for_function("location.href==="+json.dumps(base+'/opener')+" && typeof messages!=='undefined'")
                    print("checking",label,flush=True)
                    if label=='isolated_space':
                        names=[p.name for p in (data/'WebView2'/'EBWebView').iterdir() if p.is_dir()]
                        assert 'wv2profile_space-1' in [name.lower() for name in names], names
                    opener.evaluate("""(() => {localStorage.setItem('synthetic','from fixture');document.cookie='synthetic=fixture; SameSite=Lax'})()""")
                    assert not window(desktop, proc.pid, 'AerisSitePopup') and not any(path=='/unrequested' for path,_,_ in visits)
                    main=wait(lambda:window(desktop,proc.pid,'AerisPrototypeWindow'),'isolated browser window')
                    opener.send("Page.bringToFront",{})
                    def activate():
                        if opener.evaluate("document.getElementById('open-site-panel').disabled"):
                            return True
                        opener.send('Input.dispatchMouseEvent',dict(type='mousePressed',x=32,y=32,button='left',clickCount=1))
                        opener.send('Input.dispatchMouseEvent',dict(type='mouseReleased',x=32,y=32,button='left',clickCount=1))
                        if not opener.evaluate("document.getElementById('open-site-panel').disabled"):
                            click_renderer(main)
                        return opener.evaluate("document.getElementById('open-site-panel').disabled")
                    wait(activate,'trusted activation of the popup button')
                    if label=='disabled':
                        wait(lambda:any(path=='/child' for path,_,_ in visits),'fallback tab')
                        assert not window(desktop, proc.pid, 'AerisSitePopup')
                        checks[label]={'fallback_tab':True}
                        continue
                    hwnd=wait(lambda:window(desktop, proc.pid, 'AerisSitePopup'),'native popup')
                    opener.wait_for_function('messages.length===1',timeout=8000)
                    message=opener.evaluate('messages[0]')
                    assert message=={'stored':'from fixture','cookie':'synthetic=fixture'},message
                    assert opener.evaluate('!!child && !child.closed && child.opener===window')
                    assert any(path=='/child' and cookie=='synthetic=fixture' and gpc=='1' for path,cookie,gpc in visits),visits
                    size=opener.evaluate('[child.innerWidth,child.innerHeight]')
                    assert all(abs(actual-wanted)<=1 for actual,wanted in zip(size,(386,266))),size
                    if label=='normal':
                        opener.evaluate('child.document.querySelector("button").click()')
                        opener.wait_for_function("child.document.title==='denied'",timeout=5000)
                    opener.evaluate('child.close()')
                    wait(lambda:not user32.IsWindow(hwnd),'window closes')
                    assert opener.evaluate('child.closed')
                    checks[label]={'opener':True,'profile_cookie':True,'local_storage':True,'gpc':True,'size':size,'unsolicited_blocked':True,'script_close':True}
                    if label=='normal':checks[label]['notification_policy']='denied'
                finally:
                    if opener: opener.socket.close()
                    main=window(desktop,proc.pid,"AerisPrototypeWindow")
                    if main: user32.PostMessageW(main,0x10,0,0)
                    try: proc.wait(4)
                    except subprocess.TimeoutExpired: proc.terminate(); proc.wait(3)
        return checks
    finally:server.shutdown();server.server_close();user32.CloseDesktop(desktop)
if __name__=='__main__':
    result=run(Path(sys.argv[1]).resolve())
    Path(sys.argv[2]).write_text(json.dumps(result,indent=2)+'\n')
    print(result)
