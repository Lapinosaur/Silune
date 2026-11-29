"""Exercise profile-specific CSS and cross-window refresh against real WebView2 documents."""
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
import tempfile,threading,sqlite3,subprocess,os,sys,time,json
from verify_browser_privacy import close_window

def run(exe):
    values=set()
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path.startswith('/seen?'):
                values.add(self.path.split('?',1)[1]); body=b''
            else:
                body=b'''<!doctype html><html><title>Style fixture</title><body><script>
                let previous;setInterval(()=>{let css=getComputedStyle(document.body).getPropertyValue('--sample').trim()||'none';
                    if(previous!==css){previous=css;fetch('/seen?'+css);}},100);</script>'''
            self.send_response(200);self.send_header('Content-Type','text/html');self.end_headers();self.wfile.write(body)
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    def await_value(v):
        deadline=time.monotonic()+15
        while v not in values and time.monotonic()<deadline:time.sleep(.05)
        assert v in values,(v,values)
    try:
        with tempfile.TemporaryDirectory(prefix='Aeris-style-',ignore_cleanup_errors=True) as tmp:
            folder=Path(tmp)/'AerisPrototype';folder.mkdir()
            db=sqlite3.connect(folder/'library.sqlite')
            db.execute("CREATE TABLE site_styles(profile INTEGER NOT NULL,host TEXT NOT NULL,css TEXT NOT NULL,enabled INTEGER NOT NULL,PRIMARY KEY(profile,host))")
            db.executemany("INSERT INTO site_styles VALUES(?,?,?,1)",[(1,'127.0.0.1','body{--sample:first}'),(2,'127.0.0.1','body{--sample:wrong-profile}'),(1,'localhost','body{--sample:wrong-site}')]);db.commit()
            proc=subprocess.Popen([str(exe),'--open',f'http://127.0.0.1:{server.server_port}/'],env=dict(os.environ,LOCALAPPDATA=tmp))
            try:
                await_value('first')
                db.execute("UPDATE site_styles SET css='body{--sample:second}' WHERE profile=1 AND host='127.0.0.1'");db.commit();await_value('second')
                values.discard('none');db.execute("UPDATE site_styles SET enabled=0 WHERE profile=1 AND host='127.0.0.1'");db.commit();await_value('none')
                assert not values.intersection({'wrong-profile','wrong-site'})
            finally:
                db.close();close_window(proc)
    finally:
        server.shutdown();server.server_close()
    return {'site_style_applied':True,'site_style_live_refresh':True,'site_style_removal':True,'site_style_host_and_profile_scoping':True}

if __name__=='__main__':print(json.dumps(run(Path(sys.argv[1]).resolve())))
