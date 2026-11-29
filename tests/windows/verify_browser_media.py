"""Exercise media, capture, local translation availability and site shortcuts in a real browser.

Requires Playwright and Rust. The verifier builds an isolated copy of the source
with a file-backed PNG/DIB receiver in place of clipboard publication.
"""
import ctypes as c
from ctypes import wintypes as wt
import json, os, sqlite3, subprocess, sys, tempfile, threading, time, socket, struct, wave, io
from pathlib import Path
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
from playwright.sync_api import sync_playwright
from verify_browser_privacy import close_window

u=c.windll.user32
u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
k=c.windll.kernel32
def wait(predicate,what):
    end=time.monotonic()+15
    while time.monotonic()<end:
        out=predicate()
        if out:return out
        time.sleep(.05)
    raise RuntimeError("Timed out: "+what)
def window(pid,cls):
    found=[]
    @c.WINFUNCTYPE(wt.BOOL,wt.HWND,wt.LPARAM)
    def visit(h,l):
        p=wt.DWORD();u.GetWindowThreadProcessId(h,c.byref(p));s=c.create_unicode_buffer(100);u.GetClassNameW(h,s,100)
        if p.value==pid and cls==s.value:found.append(h)
        return True
    u.EnumWindows(visit,0);return next(iter(found),None)
def field(hwnd,text):
    thread=u.GetWindowThreadProcessId(hwnd,None);caller=k.GetCurrentThreadId()
    assert u.AttachThreadInput(caller,thread,True)
    old=(c.c_ubyte*256)()
    try:
        u.GetKeyboardState(old);keys=(c.c_ubyte*256).from_buffer_copy(old);keys[17]=keys[0xa2]=128
        u.SetKeyboardState(keys);u.PostMessageW(hwnd,0x100,76,1)
        wait(lambda:u.IsWindowVisible(u.FindWindowExW(hwnd,None,"AerisOmniboxVeil",None)),"address field")
    finally:u.SetKeyboardState(old);u.AttachThreadInput(caller,thread,False)
    edit=0
    while True:
        edit=u.FindWindowExW(hwnd,edit,"Edit",None);assert edit
        if u.IsWindowVisible(edit):break
    u.SendMessageW(edit,0xc,0,c.c_wchar_p(text));u.PostMessageW(edit,0x100,13,1)

def build_verifier(source, destination):
    """Build the real browser with only clipboard publication replaced by a file sink."""
    import shutil
    checkout=destination/"source";checkout.mkdir()
    for name in ("src",".cargo","Cargo.lock","Cargo.toml","build.rs","assets","web","tsconfig.json"):
        path=source/name
        if path.is_dir():shutil.copytree(path,checkout/name)
        else:shutil.copy2(path,checkout/name)
    capture=checkout/"src"/"page_capture.rs";code=capture.read_text(encoding="utf-8")
    start=code.index("    OpenClipboard(Some(hwnd))?;")
    end=code.index("\n}",start)
    code=code[:start]+"""    let _ = hwnd;
    let folder=PathBuf::from(std::env::var_os("SEARCH_CAPTURE_TEST_SINK").ok_or_else(|| invalid("Missing test sink"))?);
    std::fs::write(folder.join("frame.dib"),&dib).map_err(|err| invalid(&err.to_string()))?;
    std::fs::write(folder.join("frame.png"),png).map_err(|err| invalid(&err.to_string()))?;
    Ok(())"""+code[end:]
    if 'OpenClipboard(' in code:raise RuntimeError("Clipboard publication is still reachable")
    capture.write_text(code,encoding="utf-8")
    target=source/"target"/"capture-verifier"
    subprocess.run(["cargo","build","--locked","--target-dir",str(target)],cwd=checkout,check=True,env=dict(os.environ,SILUNE_TSC_PATH=str(source/"node_modules/typescript/bin/tsc")))
    return target/"x86_64-pc-windows-msvc"/"debug"/"silune.exe"
def png_size(sink):
    output=sink/"frame.png"
    wait(lambda:output.exists() and output.stat().st_size>=24,"captured PNG")
    header=output.read_bytes()[:24]
    assert header[:8]==b"\x89PNG\r\n\x1a\n"
    result=list(struct.unpack(">II",header[16:24]))
    dib=(sink/"frame.dib").read_bytes()
    width,negative_height=struct.unpack_from("<ii",dib,4)
    assert [width,-negative_height]==result
    return result
def run(exe,sink):
    buf=io.BytesIO()
    with wave.open(buf,"wb") as wav:
        wav.setparams((1,1,8000,0,"NONE",""));wav.writeframes(bytes([128])*8000*24)
    class Pages(BaseHTTPRequestHandler):
        def do_GET(self):
            is_media=self.path.startswith("/media.wav")
            data=buf.getvalue() if is_media else b"""<!doctype html><style>*{box-sizing:border-box}body{margin:0;min-height:1800px}#target{width:143px;height:97px;background:blue;}</style><div id=target></div><video id=v muted controls src=/media.wav></video><script>v.play().catch(()=>{});</script>"""
            if is_media and self.headers.get("Range"):
                start=int(self.headers["Range"].split("=")[1].split("-")[0]);total=len(data);data=data[start:];self.send_response(206);self.send_header("Content-Range",f"bytes {start}-{total-1}/{total}")
            else:self.send_response(200)
            self.send_header("Accept-Ranges","bytes");self.send_header("Content-Type","audio/wav" if is_media else "text/html");self.send_header("Content-Length",str(len(data)));self.end_headers();self.wfile.write(data)
        def log_message(self,*args):pass
    server=ThreadingHTTPServer(("127.0.0.1",0),Pages);threading.Thread(target=server.serve_forever,daemon=True).start()
    with socket.socket() as sock:sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="Search-render-",ignore_cleanup_errors=True) as temp:
        folder=Path(temp)/"AerisPrototype";folder.mkdir()
        db=sqlite3.connect(folder/"library.sqlite")
        db.executescript("CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL);CREATE TABLE search_shortcuts(profile INTEGER,keyword TEXT,template TEXT,PRIMARY KEY(profile,keyword));")
        db.executemany("INSERT INTO browser_options VALUES(?,?)",[("wait_video",1),("video_keys",1),("copy_only",1)])
        base=f"http://127.0.0.1:{server.server_port}"
        db.execute("INSERT INTO search_shortcuts VALUES(1,'yt',?)",(base+"/?q=%s",));db.commit();db.close()
        proc=subprocess.Popen([str(exe),'--open',base+'/'],env=dict(os.environ,SEARCH_CAPTURE_TEST_SINK=str(sink),LOCALAPPDATA=temp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"))
        try:
            with sync_playwright() as pw:
                hwnd=wait(lambda:window(proc.pid,"AerisPrototypeWindow"),"window")
                def connect():
                    try:return pw.chromium.connect_over_cdp(f"http://127.0.0.1:{port}",timeout=1200)
                    except Exception:return None
                import urllib.request
                def ready():
                    try:return any(base in x.get("url","") for x in json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list",timeout=1)))
                    except OSError:return False
                wait(ready,"fixture target");browser=wait(connect,"WebView2");page=browser.contexts[0].pages[0];page.wait_for_url(base+"/",timeout=8000)
                page.wait_for_function("document.querySelector('#v')?.readyState>=2")
                page.wait_for_timeout(600)
                assert page.evaluate("v.paused && v.currentTime<.3"),"autoplay was not held"
                page.click("#v",position={"x":15,"y":10})
                page.evaluate("v.pause();v.setAttribute('tabindex','0');v.focus();v.currentTime=6")
                page.wait_for_function("Math.abs(v.currentTime-6)<.1 && !v.seeking",timeout=4000)
                page.keyboard.press("ArrowRight");page.wait_for_function("v.currentTime>10.5 && v.currentTime<11.5")
                page.evaluate("v.pause(); v.focus()");page.wait_for_function("v.paused");page.keyboard.press("Space");page.wait_for_function("!v.paused",timeout=3500)
                result=dict(autoplay_held=True,native_video_keys=True,translator_api=page.evaluate("typeof Translator"),translator_en_fr=page.evaluate("Translator.availability({sourceLanguage:'en',targetLanguage:'fr'})"));print(result,flush=True)
                field(hwnd,"yt café & x");page.wait_for_url("**/?q=*")
                assert page.url.endswith("caf%C3%A9%20%26%20x"),page.url
                result["keyword_encoded"]=True
                for mode,name in [(1,"visible"),(2,"whole_page"),(0,"element"),(0,"area")]:
                    (sink/"frame.png").unlink(missing_ok=True)
                    field(hwnd,["Capture area or element","Capture visible page","Capture whole page"][mode]);print("capture",name,flush=True)
                    if mode==0:
                        page.wait_for_selector("[aria-label='Select a capture area or page element']")
                        if name=="element":page.mouse.click(41,31)
                        else:
                            page.mouse.move(22,15);page.mouse.down();page.mouse.move(132,89,steps=5);page.mouse.up()
                    result[name]=png_size(sink)
                assert result["whole_page"][1]>=1800 and result["visible"][1]<1800
                assert result["element"]==[143,97],result
                assert result["area"]==[110,74],result
                return result
        finally:close_window(proc);server.shutdown()
if __name__=="__main__":
    source=Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="Search-capture-verifier-",ignore_cleanup_errors=True) as tmp:
        sink=Path(tmp); result=run(build_verifier(source,sink),sink)
    Path(sys.argv[2]).write_text(json.dumps(result,indent=2)+"\n",encoding="utf-8")
    print(result)
