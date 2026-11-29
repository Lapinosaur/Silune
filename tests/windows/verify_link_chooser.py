"""Exercise Space choice, cancellation, saved destinations and host rules on a disposable profile."""
import ctypes
import json
import os
import socket
import urllib.request
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from verify_link_preview import user, windows, wait


def run(exe):
    requests = []
    class Site(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(f"<title>Workspace fixture</title><a href='http://127.0.0.1:{server.server_port}/from-page' target='_blank'>Open target</a>".encode())
        def log_message(self, *_):
            pass
    server = ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    checks = {}
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-LinkChoices-", ignore_cleanup_errors=True) as root:
            data = Path(root) / "AerisPrototype"
            data.mkdir()
            db = sqlite3.connect(data / "library.sqlite", timeout=6)
            db.executescript("""
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('spaces',1),('spaces.links',1),('links.ask',1);
                CREATE TABLE profiles(id INTEGER PRIMARY KEY,name TEXT NOT NULL);
                INSERT INTO profiles VALUES(1,'Personal'),(2,'Office');
                CREATE TABLE spaces(id INTEGER PRIMARY KEY,profile INTEGER NOT NULL,name TEXT NOT NULL,deck TEXT);
                INSERT INTO spaces VALUES(1,1,'Home',NULL),(2,1,'Reading',NULL),(3,2,'Work',NULL);
            """)
            def launch(paths, interaction):
                urls=[f"http://127.0.0.1:{server.server_port}/"+p for p in paths]
                proc=subprocess.Popen([exe, "--open-links", *urls], env=dict(os.environ,LOCALAPPDATA=root))
                try:
                    hwnd=wait(lambda:next(iter(windows(proc.pid,"AerisPrototypeWindow")),None),"browser window")
                    interaction(proc)
                    user.PostMessageW(hwnd,0x10,0,0)
                    assert proc.wait(12)==0
                finally:
                    if proc.poll() is None:
                        proc.terminate()
                        proc.wait()
            def picker(proc):
                dlg=wait(lambda:next(iter(windows(proc.pid,"#32770")),None),"Space picker")
                listed=wait(lambda:user.GetDlgItem(dlg,101),"Space list")
                assert user.SendMessageW(listed,0x18b,0,0)==3
                return dlg,listed
            def cancel_then_choose(proc):
                dlg,rows=picker(proc)
                assert user.SendMessageW(rows,0x188,0,0)==0
                user.PostMessageW(rows,0x100,0x1b,1)
                wait(lambda: not user.IsWindow(dlg),"cancel first link")
                dlg,rows=picker(proc)
                assert "/cancelled" not in requests and "/choose" not in requests
                user.PostMessageW(rows,0x100,ord("2"),1)
                wait(lambda:"/choose" in requests,"number selects Reading")
            launch(["cancelled","choose"],cancel_then_choose)
            assert "/cancelled" not in requests
            assert db.execute("SELECT space FROM link_choices WHERE site='127.0.0.1'").fetchone()==(2,)
            checks["number_opens_chosen_space_and_cancel_advances_queue_without_loading"]=True
            # An unrelated last-active Space must not override this site's previous choice.
            with db:
                db.execute("DELETE FROM session")
            def choose_default(proc):
                _,rows=picker(proc)
                assert user.SendMessageW(rows,0x188,0,0)==1
                user.PostMessageW(rows,0x100,13,1)
                wait(lambda:"/remembered" in requests,"Return uses marked Space")
            launch(["remembered"], choose_default)
            checks["return_uses_sites_previous_choice_after_restart"]=True
            def click_row(proc):
                _,rows=picker(proc)
                rect=(ctypes.c_long*4)()
                assert user.SendMessageW(rows,0x198,0,ctypes.byref(rect))>=0 and rect[3]>rect[1]
                x=(rect[0]+rect[2])//2
                y=(rect[1]+rect[3])//2
                user.SendMessageW(rows,0x201,1,(y<<16)|x)
                user.SendMessageW(rows,0x202,0,(y<<16)|x)
                wait(lambda:"/clicked" in requests,"single click opens the row")
            launch(["clicked"],click_row)
            assert db.execute("SELECT space FROM link_choices WHERE site='127.0.0.1'").fetchone()==(1,)
            checks["single_click_opens_the_selected_space"]=True
            def create_rule(proc):
                dlg,rows=picker(proc)
                user.PostMessageW(rows,0x100,0x20,1)
                wait(lambda:user.SendMessageW(user.GetDlgItem(dlg,102),0xf0,0,0)==1,"Always checked")
                user.PostMessageW(rows,0x100,0x63,1)
                wait(lambda:"/rule" in requests,"keypad chooses other profile")
            launch(["rule"],create_rule)
            assert db.execute("SELECT host,space FROM space_routes").fetchall()==[("127.0.0.1",3)]
            checks["space_toggles_always_and_keypad_selects_cross_profile_rule"]=True
            def direct(proc):
                wait(lambda:"/direct" in requests,"saved rule navigates without chooser")
                assert not windows(proc.pid,"#32770")
            launch(["direct"],direct)
            checks["saved_domain_rule_bypasses_later_prompts"]=True
            # Leave a window open on Work, then deliver an outside link before any new
            # window is created. The second scenario originates from a different Space.
            with db:
                db.execute("INSERT OR REPLACE INTO workspace_settings VALUES('links.ask',0)")
                db.execute("DELETE FROM session")
            target_url=f"http://127.0.0.1:{server.server_port}/peer-ready"
            env=dict(os.environ,LOCALAPPDATA=root)
            with socket.socket() as sock:
                sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
            env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"]=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
            target=subprocess.Popen([exe,"--open-full",target_url],env=env)
            source=None
            try:
                target_hwnd=wait(lambda:next(iter(windows(target.pid,"AerisPrototypeWindow")),None),"Space owner")
                wait(lambda:"/peer-ready" in requests,"target Space ready")
                outside=f"http://127.0.0.1:{server.server_port}/from-outside"
                incoming=subprocess.Popen([exe,"--open",outside],env=env)
                try:
                    assert incoming.wait(8)==0
                finally:
                    if incoming.poll() is None:incoming.terminate();incoming.wait()
                wait(lambda:"/from-outside" in requests,"routed request in existing window")
                checks["external_rule_reuses_window_showing_destination"]=True
                page_url=f"http://localhost:{server.server_port}/source"
                # This is a separate process in a different Space and sign-in store.
                with db:
                    db.execute("INSERT OR REPLACE INTO session VALUES(2,?)",[json.dumps({"space":1,"active":0,"tabs":[{"url":page_url}]})])
                source=subprocess.Popen([exe,"--open-full",page_url],env=env)
                source_hwnd=wait(lambda:next(iter(windows(source.pid,"AerisPrototypeWindow")),None),"source window")
                wait(lambda:"/source" in requests,"source Space ready")
                def endpoint():
                    try:
                        with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as response:
                            return json.load(response)["webSocketDebuggerUrl"]
                    except OSError:return None
                from playwright.sync_api import sync_playwright
                with sync_playwright() as play:
                    browser=play.chromium.connect_over_cdp(wait(endpoint,"source inspector"))
                    pages=lambda:[p for context in browser.contexts for p in context.pages]
                    page=wait(lambda:next((p for p in pages() if p.url==page_url),None),"source page")
                    page.get_by_text("Open target").click()
                    wait(lambda:"/from-page" in requests,"routed target tab")
                    assert page.url==page_url
                for proc,hwnd in [(source,source_hwnd),(target,target_hwnd)]:
                    user.PostMessageW(hwnd,0x10,0,0);assert proc.wait(12)==0
                states={json.loads(row[0])["space"]:json.loads(row[0]) for row in db.execute("SELECT state FROM session")}
                assert all(any(t["url"].endswith(path) for t in states[3]["tabs"]) for path in ("/from-page","/from-outside")),states
                assert any(t["url"]==page_url for t in states[1]["tabs"])
                checks["page_opened_link_reaches_target_space_and_keeps_source_window"]=True
            finally:
                for proc in (source,target):
                    if proc is not None and proc.poll() is None:proc.terminate();proc.wait()
            db.close()
    finally:
        server.shutdown()
        server.server_close()
    return checks

if __name__=="__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))

