"""Two native windows hand off an asynchronously rendered page, an inner scroller and navigation history."""
import ctypes,json,os,sqlite3,subprocess,sys,tempfile,threading,time
from collections import Counter
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit,parse_qs
from verify_link_preview import user,windows,wait

def run(exe):
    readings={};requests=Counter();commands={};late_seen=threading.Event()
    class Site(BaseHTTPRequestHandler):
        def reply(self,text,kind="text/html"):
            self.send_response(200);self.send_header("Content-Type",kind);self.send_header("Cache-Control","no-store");self.end_headers();self.wfile.write(text.encode())
        def redirect(self,url,code):
            self.send_response(code);self.send_header("Location",url);self.send_header("Cache-Control","no-store");self.end_headers()
        def do_POST(self):
            assert self.path=="/submit";self.rfile.read(int(self.headers["Content-Length"]));requests['post']+=1
            self.redirect('/receipt#done',303)
        def do_GET(self):
            path=urlsplit(self.path).path;params=parse_qs(urlsplit(self.path).query)
            if path=='/report':
                who=params['who'][0]
                readings[who]=(params['path'][0],int(params['x'][0]),int(params['y'][0]),int(params['outer'][0]),int(params['offset'][0]))
                if who=="peer" and params['rendered']==['no']:late_seen.set()
                self.reply(commands.pop(who,''),'text/plain');return
            requests[path]+=1
            if path=="/redirect":self.redirect("/read#entry",302);return
            if path=="/primer":
                self.reply("<title>Primer</title><script>sessionStorage.reader='original';setTimeout(()=>location.assign('/redirect'),2200)</script>");return
            if path=='/favicon.ico':self.reply('');return
            self.reply("""<!doctype html><meta name=viewport content="width=device-width"><style>
            *{box-sizing:border-box}html,body{margin:0;padding:0}#reader{overflow:auto;height:450px;width:90vw}#content{width:2300px}#chapter{height:300px}#tail{height:2500px}
            </style><title>Reading fixture</title><main></main><script>
            const who=sessionStorage.reader||'peer',root=document.querySelector('main');
            function render(){root.innerHTML='<div style="height:380px"></div><div id="reader"><div id="content"><div style="height:'+(who==='original'?1320:1540)+'px"></div><section id="chapter">Chapter</section><div id=tail></div></div></div><div style="height:2400px"></div>';}
            if(location.pathname==='/read'){if(who==='original')render();else setTimeout(render,2700);}
            else root.textContent='Receipt';
            setInterval(async()=>{
                if(document.visibilityState!=='visible')return;
                const r=document.getElementById('reader'),section=document.getElementById('chapter');
                const q=new URLSearchParams({who,path:location.pathname+location.hash,x:Math.round(r?.scrollLeft||0),y:Math.round(r?.scrollTop||0),outer:Math.round(scrollY),offset:Math.round(section&&r?section.getBoundingClientRect().top-r.getBoundingClientRect().top:0),rendered:r?'yes':'no'});
                const cmd=await(await fetch('/report?'+q)).text();
                if(cmd==='scroll'){window.scrollTo({top:340,behavior:'instant'});r.scrollTo({top:1330,left:170,behavior:'instant'});}
                if(cmd==='fragment')location.hash='appendix';
                if(cmd==='submit'){const form=document.createElement('form');form.method='POST';form.action='/submit';root.append(form);form.submit();}
            },160);
            </script>""")
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(("127.0.0.1",0),Site)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    base=f"http://127.0.0.1:{server.server_port}"
    def click(h,x,y):
        d=user.GetDpiForWindow(h)/96
        pt=round(x*d)|(round(y*d)<<16)
        user.PostMessageW(h,0x201,1,pt);user.PostMessageW(h,0x202,0,pt)
    def read(who):return readings.get(who,('',0,0,0,0))
    def await_(fn,reason):
        until=time.monotonic()+24
        while time.monotonic()<until:
            if fn():return
            time.sleep(.1)
        raise AssertionError((reason,readings,dict(requests),last_detail()))
    def last_detail():
        try:return db.execute("SELECT url,x,y,state FROM shared_visits LEFT JOIN shared_reading_details USING(twin,step) ORDER BY step DESC LIMIT 4").fetchall()
        except sqlite3.Error:return []
    procs=[]
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-Reading-",ignore_cleanup_errors=True) as tmp:
            data=Path(tmp)/"AerisPrototype";data.mkdir()
            db=sqlite3.connect(data/"library.sqlite",timeout=6)
            with db:
                db.executescript("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);CREATE TABLE tab_sharing(id INTEGER PRIMARY KEY,enabled INTEGER NOT NULL,epoch INTEGER NOT NULL);INSERT INTO tab_sharing VALUES(1,1,1)")
                for slot,url in [(1,base+'/primer'),(2,'aeris://history')]:
                    db.execute("INSERT INTO session VALUES(?,?)",[slot,json.dumps({"tabs":[{"url":url}],"active":0})])
            env=dict(os.environ,LOCALAPPDATA=tmp)
            def launch():
                p=subprocess.Popen([exe],env=env);procs.append(p)
                return wait(lambda:next(iter(windows(p.pid,"AerisPrototypeWindow")),None),"browser window")
            first=launch()
            await_(lambda:read('original')[0]=='/read#entry','original committed redirect')
            second=launch();time.sleep(1.7)
            commands['original']='scroll'
            await_(lambda:any(row[1:3]==(0,340) and row[3] and '"chapter",-10' in row[3] for row in last_detail()),'nested anchor stored')
            click(second,72,98)
            await_(lambda:late_seen.is_set(),'second document open before its content rendered')
            await_(lambda:read('peer')==('/read#entry',170,1550,340,-10),'late anchor restoration with 220 px of extra content')
            time.sleep(1.4)
            assert read('peer')==('/read#entry',170,1550,340,-10)
            commands['original']='fragment'
            await_(lambda:read('peer')[0]=='/read#appendix','fragment synchronized')
            commands['original']='submit'
            await_(lambda:read('peer')[0]=='/receipt#done' and read('original')[0]=='/receipt#done','POST/303 landing page shared')
            click(second,105,24)
            await_(lambda:read('peer')[0]=='/read#appendix' and read('original')[0]=='/read#appendix','back to fragment in both')
            click(second,105,24)
            await_(lambda:read('peer')[0]=='/read#entry','back within document')
            click(second,134,24)
            await_(lambda:read('peer')[0]=='/read#appendix','forward within document')
            click(second,134,24)
            await_(lambda:read('peer')[0]=='/receipt#done','forward to receipt')
            assert requests['post']==1
            assert not db.execute("SELECT count(*) FROM shared_visits WHERE url LIKE '%/submit' OR url LIKE '%/redirect'").fetchone()[0]
            for p in procs:
                for h in windows(p.pid,'AerisPrototypeWindow'):user.PostMessageW(h,0x10,0,0)
                assert p.wait(14)==0
            db.close()
    finally:
        for p in procs:
            if p.poll() is None:p.terminate();p.wait()
        server.shutdown();server.server_close()
    return {"nested_horizontal_vertical_scroll_restored":True,"late_content_does_not_erase_saved_position":True,"anchor_tracks_changed_layout":True,"redirect_skips_intermediate_url":True,"fragment_back_and_forward_in_peer":True,"post_redirect_get_is_not_resubmitted":True}
if __name__=='__main__':print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))
