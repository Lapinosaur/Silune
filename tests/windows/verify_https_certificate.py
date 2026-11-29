import base64, hashlib, json, os, shutil, socket, socketserver, sqlite3, ssl, subprocess, sys, tempfile, threading, time
from pathlib import Path
from verify_browser_privacy import close_window
def check(exe):
    openssl=shutil.which('openssl') or str(Path(os.environ['ProgramFiles'])/'Git'/'usr'/'bin'/'openssl.exe')
    with tempfile.TemporaryDirectory(prefix='Search-TLS-',ignore_cleanup_errors=True) as tmp:
        path=Path(tmp);cert=path/'cert.pem';key=path/'key.pem'
        subprocess.run([openssl,'req','-x509','-newkey','rsa:2048','-nodes','-days','1','-subj','/CN=search-fixture.example','-addext','subjectAltName=DNS:search-fixture.example','-keyout',str(key),'-out',str(cert)],check=True,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        pub=subprocess.check_output([openssl,'x509','-in',str(cert),'-pubkey','-noout'])
        der=subprocess.check_output([openssl,'pkey','-pubin','-outform','DER'],input=pub)
        spki=base64.b64encode(hashlib.sha256(der).digest()).decode()
        ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER);ctx.load_cert_chain(cert,key)
        events=[]
        class Handler(socketserver.BaseRequestHandler):
            def handle(self):
                s=self.request;s.settimeout(4)
                try:
                    if s.recv(1,socket.MSG_PEEK)==b'\x16':
                        events.append('tls')
                        with ctx.wrap_socket(s,server_side=True) as ss:
                            if ss.recv(4096).startswith(b'GET /probe'):
                                events.append('https');ss.sendall(b'HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok')
                    elif s.recv(4096).startswith(b'GET /probe'):
                        events.append('http');s.sendall(b'HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok')
                except OSError:pass
        server=socketserver.ThreadingTCPServer(('127.0.0.1',0),Handler);threading.Thread(target=server.serve_forever,daemon=True).start()
        result={}
        try:
            for trusted in [True,False]:
                events.clear();profile=path/str(trusted);dbdir=profile/'AerisPrototype';dbdir.mkdir(parents=True)
                db=sqlite3.connect(dbdir/'library.sqlite');db.execute('CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)');db.execute("INSERT INTO browser_options VALUES('https_first',1)");db.commit();db.close()
                args='--no-proxy-server --host-resolver-rules="MAP search-fixture.example 127.0.0.1"'
                if trusted:args+=' --ignore-certificate-errors-spki-list='+spki
                proc=subprocess.Popen([str(exe),'--open',f'http://search-fixture.example:{server.server_address[1]}/probe'],env=dict(os.environ,LOCALAPPDATA=str(profile),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args))
                try:
                    deadline=time.monotonic()+12
                    while time.monotonic()<deadline and ('https' if trusted else 'tls') not in events:time.sleep(.05)
                    time.sleep(.75 if trusted else 2)
                    actual=list(events);assert 'tls' in actual and 'http' not in actual and ('https' in actual)==trusted,(actual,trusted)
                    result['trusted_local_certificate' if trusted else 'rejected_local_certificate']=actual
                finally:close_window(proc)
        finally:server.shutdown();server.server_close()
        return result
if __name__=='__main__':
    result=check(Path(sys.argv[1]).resolve());Path(sys.argv[2]).write_text(json.dumps(result,indent=2)+'\n');print(result)
