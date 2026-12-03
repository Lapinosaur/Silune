"""Exercise automatic archive, restart, retention, profile isolation and foreground recovery."""
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import time
from unittest.mock import patch

from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import wait
from verify_windows_setup import endpoint

def run(exe):
    destination = "https://archive-fixture.test/retired"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder = Path(tmp) / "AerisPrototype"
        folder.mkdir()
        database = folder / "library.sqlite"
        with sqlite3.connect(database) as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY, state TEXT NOT NULL);
                CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO workspace_settings VALUES('tabs.close.after',1),('spaces',1);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1);
            """)
            deck = {"active":0,"tabs":[{"url":"aeris://history"},{"url":destination,"touched":int(time.time())-13*3600}]}
            db.execute("INSERT INTO session VALUES(1,?)",[json.dumps(deck)])
        def archived():
            with sqlite3.connect(database) as db:
                return db.execute("SELECT store,url FROM archived_tabs").fetchall()
        with application(exe,tmp):
            wait(lambda: (1,destination) in archived(),"automatic retirement")
        with sqlite3.connect(database) as db:
            assert destination not in [r["url"] for r in json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])["tabs"]]
            db.execute("INSERT INTO profiles(id,name) VALUES(2,'Work')")
            db.execute("INSERT INTO spaces(id,profile,name) VALUES(2,2,'Office')")
            db.execute("INSERT INTO archived_tabs(store,url,title,closed) VALUES(1,'https://expired.test','Expired',unixepoch()-31*86400),(2,'https://work.test/','Work only',unixepoch())")
            db.execute("INSERT INTO archived_tabs(store,url,title,closed) VALUES(2,'https://delete.test/','Remove me',unixepoch())")
        for space,expected,excluded in [(2,"Work only",destination),(1,destination,"Work only")]:
            with sqlite3.connect(database) as db:
                db.execute("UPDATE session SET state=? WHERE id=1",[json.dumps({"space":space,"active":0,"tabs":[{"url":"aeris://history"}]})])
            with socket.socket() as sock:
                sock.bind(("127.0.0.1",0))
                port=sock.getsockname()[1]
            with patch.dict(os.environ, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1 --proxy-server=http://127.0.0.1:1"),application(exe,tmp),sync_playwright() as pw:
                ctx=pw.chromium.connect_over_cdp(wait(lambda:endpoint(port),"WebView2")).contexts[0]
                def find_history():
                    ctx.cookies()
                    return next((p for p in ctx.pages if p.title()=="History"),None)
                history=wait(find_history,"history")
                history.get_by_role("button",name="Archived tabs",exact=True).click()
                panel=history.locator("#history-archive-view")
                panel.locator(".archive-row").first.wait_for()
                assert expected in panel.inner_text() and excluded not in panel.inner_text() and "Expired" not in panel.inner_text()
                if space==2:
                    remove = panel.get_by_role("button",name="Remove Remove me",exact=True)
                    remove.click()
                    history.get_by_role("button",name="Cancel",exact=True).click()
                    assert remove.is_visible()
                    remove.click()
                    history.get_by_role("button",name="Delete",exact=True).click()
                    remove.wait_for(state="detached")
                    panel.get_by_role("button",name="Clear archive",exact=True).click()
                    history.get_by_role("button",name="Delete",exact=True).click()
                    panel.get_by_text("No archived tabs.",exact=True).wait_for()
                else:
                    history.get_by_role("searchbox").fill("missing")
                    panel.get_by_text("No archived tabs match your search.").wait_for()
                    history.get_by_role("searchbox").fill("retired")
                    ctx.route(destination,lambda route:route.fulfill(content_type="text/html",body="<title>Recovered</title>"))
                    panel.get_by_role("button",name="Reopen",exact=False).click()
                    def recovered():
                        ctx.cookies()
                        return next((p for p in ctx.pages if p.url==destination and p.title()=="Recovered"),None)
                    page=wait(recovered,"recovered tab")
                    assert page.evaluate("document.visibilityState")== "visible"
                    assert (1,destination) not in archived()
        assert archived()==[]
        with sqlite3.connect(database) as db:
            saved=json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
            assert saved["tabs"][saved["active"]]["url"]==destination
    print("Passed automatic retirement, restart, two profiles, retention, search, cancel, remove, clear, foreground restoration and consumption.")
if __name__=="__main__":
    run(str(Path(sys.argv[1]).resolve()))
