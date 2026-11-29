"""Verify Tab-to-search, scoped field editing, and OpenSearch discovery on an isolated WebView2 profile."""
import ctypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import urllib.request
from playwright.sync_api import sync_playwright
from verify_link_preview import wait, windows, user

def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    checks={}
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        port=sock.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="Aeris-SiteSearch-",ignore_cleanup_errors=True) as tmp:
        data=Path(tmp)/"AerisPrototype"
        data.mkdir()
        db=sqlite3.connect(data/"library.sqlite",timeout=5)
        db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
        db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"active":0,"tabs":[{"url":"aeris://scroll"}]})])
        db.execute("CREATE TABLE search_shortcuts(profile INTEGER NOT NULL,keyword TEXT NOT NULL,template TEXT NOT NULL,PRIMARY KEY(profile,keyword))")
        db.execute("INSERT INTO search_shortcuts VALUES(1,'docs','https://docs.example.test/query?term=%s')")
        db.execute("CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL)")
        db.execute("INSERT INTO browser_options VALUES('top_suggestion',1)")
        db.execute("CREATE TABLE entries(kind TEXT,url TEXT,title TEXT,PRIMARY KEY(kind,url))")
        db.execute("INSERT INTO entries VALUES('aeris://bookmarks','https://book.example.test/pinned','Field selection sample')")
        db.commit()
        proc=subprocess.Popen([exe],env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"),stdout=sys.stderr,stderr=sys.stderr)
        try:
            hwnd=wait(lambda:next(iter(windows(proc.pid,"AerisPrototypeWindow")),None),"main window")
            def endpoint():
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as resp:return json.load(resp)["webSocketDebuggerUrl"]
                except OSError:return None
            with sync_playwright() as play:
                browser=play.chromium.connect_over_cdp(wait(endpoint,"debug endpoint"))
                context=browser.contexts[0]
                page=wait(lambda:next(iter(context.pages), None),"web content")
                def empty(route):route.fulfill(content_type="text/html",body="<title>Results</title>")
                context.route("https://**/*",empty)
                def fixture(route):
                    host=route.request.url.split('/')[2]
                    if route.request.url.endswith('/engine.xml'):
                        dest="https://other.example.test" if host.startswith("foreign.") else "https://"+host
                        body=f'<OpenSearchDescription><ShortName>Unsafe display name</ShortName><Url type="text/html" template="{dest}/find?q={{searchTerms}}"/></OpenSearchDescription>'
                        route.fulfill(content_type="application/opensearchdescription+xml",body=body)
                    else:route.fulfill(content_type="text/html",body='<link rel="search" type="application/opensearchdescription+xml" href="/engine.xml"><title>Catalog</title>')
                context.route("https://*.catalog.test/**",fixture)
                page.goto("https://sample.catalog.test/")
                def learned():
                    return db.execute("SELECT host,template FROM learned_search_sites ORDER BY rowid").fetchall()
                for _ in range(75):
                    page.wait_for_timeout(80)
                    if learned():break
                assert learned()==[("sample.catalog.test","https://sample.catalog.test/find?q=%s")],learned()
                checks["same_origin_opensearch_saved_with_its_host_name"]=True
                page.goto("https://foreign.catalog.test/")
                page.wait_for_timeout(500)
                assert len(learned())==1
                checks["cross_origin_search_template_rejected"]=True
                def text(h):
                    buf=ctypes.create_unicode_buffer(1024);user.SendMessageW(h,0x0D,len(buf),ctypes.byref(buf));return buf.value
                def address():
                    # Use the Ctrl+L entry point, regardless of WebView focus.
                    thread=user.GetWindowThreadProcessId(hwnd,None)
                    own=ctypes.windll.kernel32.GetCurrentThreadId()
                    assert user.AttachThreadInput(own,thread,True)
                    original=(ctypes.c_ubyte*256)()
                    assert user.GetKeyboardState(original)
                    try:
                        keys=(ctypes.c_ubyte*256).from_buffer_copy(original)
                        keys[0x11]=keys[0xa2]=0x80
                        assert user.SetKeyboardState(keys)
                        user.PostMessageW(hwnd,0x100,ord("L"),1)
                        return wait(lambda:next(iter(windows(proc.pid,"Edit",hwnd)),None),"address field")
                    finally:
                        user.SetKeyboardState(original);user.AttachThreadInput(own,thread,False)
                def type_chars(edit, words):
                    for char in words:user.PostMessageW(edit,0x102,ord(char),1)
                    wait(lambda:text(edit)==words,"typed text: "+words)
                def enter_site(edit,token,label):
                    user.SendMessageW(edit,0xb1,0,-1)
                    type_chars(edit,token)
                    wait(lambda:windows(proc.pid,"ListBox",hwnd),"site offer for "+token)
                    user.PostMessageW(edit,0x100,9,1)
                    wait(lambda:any(text(s)==label for s in windows(proc.pid,"Static",edit)),"chip "+label)
                    assert text(edit)==""
                def visit(token,label,query,url):
                    edit=address()
                    enter_site(edit,token,label)
                    type_chars(edit,query)
                    user.PostMessageW(edit,0x100,13,1)
                    page.wait_for_url(url,timeout=9000)
                visit("red","Reddit","cats & dogs","https://www.reddit.com/search/?q=cats%20%26%20dogs")
                visit("yt","YouTube","paper","https://www.youtube.com/results?search_query=paper")
                checks["native_tab_chip_and_built_in_aliases_navigate"]=True
                visit("samp","sample.catalog.test","two words","https://sample.catalog.test/find?q=two%20words")
                checks["learned_site_selects_and_routes_escaped_query"]=True
                visit("doc","docs.example.test","notes","https://docs.example.test/query?term=notes")
                checks["profile_keyword_offered_as_a_chip"]=True
                edit=address()
                enter_site(edit,"gh","GitHub")
                user.PostMessageW(edit,0x100,8,1)
                wait(lambda:not windows(proc.pid,"Static",edit),"empty Backspace removed chip")
                type_chars(edit,"docs direct")
                user.PostMessageW(edit,0x100,13,1)
                page.wait_for_url("https://docs.example.test/query?term=direct",timeout=9000)
                checks["backspace_leaves_scope_and_direct_keyword_remains_available"]=True
                edit=address()
                user.SendMessageW(edit,0xb1,0,-1)
                type_chars(edit,"field selec")
                lst=wait(lambda:next(iter(windows(proc.pid,"ListBox",hwnd)),None),"matching bookmark")
                assert user.SendMessageW(lst,0x188,0,0)==0
                user.PostMessageW(edit,0x100,13,1)
                page.wait_for_url("https://book.example.test/pinned",timeout=9000)
                checks["return_opens_preselected_profile_bookmark"]=True
                edit=address()
                user.SendMessageW(edit,0xb1,0,-1)
                type_chars(edit,"field selec")
                lst=wait(lambda:next(iter(windows(proc.pid,"ListBox",hwnd)),None),"matching bookmark after visit")
                user.PostMessageW(edit,0x100,0x26,1)
                wait(lambda:user.SendMessageW(lst,0x188,0,0)==-1,"Up releases preselection")
                user.PostMessageW(edit,0x100,13,1)
                page.wait_for_url("**/*field%20selec*",timeout=9000)
                checks["up_then_return_searches_the_original_words"]=True
        finally:
            db.close()
            if proc.poll() is None:
                for h in windows(proc.pid,"AerisPrototypeWindow"):user.PostMessageW(h,0x10,0,0)
                try:proc.wait(timeout=5)
                except subprocess.TimeoutExpired:proc.terminate();proc.wait()
    return checks

if __name__=="__main__":print(json.dumps(verify(str(Path(sys.argv[1]).resolve())),indent=2))
