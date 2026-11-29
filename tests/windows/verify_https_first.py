"""Observe HTTPS upgrade and HTTP fallback on an isolated WebView2 profile and loopback server."""
import json, os, socketserver, sqlite3, subprocess, sys, tempfile, threading, time
from pathlib import Path
from verify_browser_privacy import close_window
def run(exe):
    events=[]
    class Handler(socketserver.BaseRequestHandler):
        def handle(self):
            self.request.settimeout(3)
            try:data=self.request.recv(4096)
            except OSError:return
            if data.startswith(b'\x16\x03'):
                events.append('tls');self.request.sendall(b'HTTP/1.0 400 Bad Request\r\n\r\n')
            elif data.startswith(b'GET /probe'):
                events.append('http');self.request.sendall(b'HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\n\r\nok')
    server=socketserver.ThreadingTCPServer(('127.0.0.1',0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        result={}
        for label,enabled,host in [('off',0,'search-fixture.example'),('upgrade_fallback',1,'search-fixture.example'),('local_exemption',1,'localhost')]:
            events.clear()
            with tempfile.TemporaryDirectory(prefix='Search-HTTPS-',ignore_cleanup_errors=True) as tmp:
                dir=Path(tmp)/'AerisPrototype';dir.mkdir()
                db=sqlite3.connect(dir/'library.sqlite');db.execute('CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)')
                db.execute('INSERT INTO browser_options VALUES(?,?)',('https_first',enabled));db.commit();db.close()
                url=f'http://{host}:{server.server_address[1]}/probe'
                env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--no-proxy-server --host-resolver-rules="MAP search-fixture.example 127.0.0.1"')
                proc=subprocess.Popen([str(exe),'--open',url],env=env)
                try:
                    end=time.monotonic()+12
                    while 'http' not in events and time.monotonic()<end:time.sleep(.06)
                    actual=list(events)
                    if label=='upgrade_fallback':assert actual and actual[0]=='tls' and actual[-1]=='http',(label,actual)
                    else:assert actual==['http'],(label,actual)
                    result[label]=actual
                finally:close_window(proc)
        return result
    finally: server.shutdown();server.server_close()
if __name__=='__main__':
    checks=run(Path(sys.argv[1]).resolve());Path(sys.argv[2]).write_text(json.dumps(checks,indent=2)+'\n');print(checks)
