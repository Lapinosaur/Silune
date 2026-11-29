"""Measure rendered page colours on a disposable WebView2 profile."""
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import urllib.request
from playwright.sync_api import sync_playwright
from verify_link_preview import wait
from verify_browser_controls import application


def run(exe):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
        data = Path(root) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"dark":True,"active":0,"tabs":[{"url":"aeris://scroll"}]})])
            db.execute("CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL)")
            db.executemany("INSERT INTO visual_preferences VALUES(?,?)",[("pages.dusk",1),("look.system",0)])
            db.execute("CREATE TABLE site_dusk(profile INTEGER,host TEXT,darken INTEGER,PRIMARY KEY(profile,host))")
            db.execute("INSERT INTO site_dusk VALUES(1,'original.example.test',0)")
        db.close()
        with socket.socket() as sock:
            sock.bind(("127.0.0.1",0))
            port = sock.getsockname()[1]
        os.environ["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
        def endpoint():
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version", timeout=1) as r:
                    return json.load(r)["webSocketDebuggerUrl"]
            except OSError:
                return None
        with application(exe,root), sync_playwright() as pw:
            browser = pw.chromium.connect_over_cdp(wait(endpoint,"page inspector"))
            context = browser.contexts[0]
            page = wait(lambda: next(iter(context.pages),None),"page")
            def fixture(route):
                dark = "night." in route.request.url
                body = "#151515" if dark else "#fafafa"
                ink = "#eeeeee" if dark else "#161616"
                route.fulfill(content_type="text/html",body=f"<style>html,body{{min-height:100vh;background:{body};color:{ink}}}article{{background:{body};color:{ink}}}</style><title>Reading sample</title><article>Read this page</article>")
            context.route("https://*.example.test/**", fixture)
            page.goto("https://day.example.test/")
            page.wait_for_function("window.__officeDusk?.state().mode === 'colours'",timeout=15000)
            assert page.locator("article").evaluate("e=>getComputedStyle(e).backgroundColor") != "rgb(250, 250, 250)"
            page.goto("https://night.example.test/")
            page.wait_for_function("window.__officeDusk?.state().native === true")
            assert page.evaluate("__officeDusk.state().mode")=="none"
            page.goto("https://www.original.example.test/")
            page.wait_for_function("window.__officeDusk?.state().native === false")
            assert page.evaluate("__officeDusk.state().mode")=="none"
        return {"light_page_uses_colour_rules":True,"native_dark_page_is_preserved":True,"site_exception_applies_to_www_alias":True}

if __name__ == "__main__":
    print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))
