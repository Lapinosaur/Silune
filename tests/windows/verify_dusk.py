"""Measure rendered page colours on a disposable WebView2 profile."""
import json
import io
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
import urllib.request
from playwright.sync_api import sync_playwright
from PIL import Image
from verify_address_line import shortcut
from verify_link_preview import wait, windows, user
from verify_browser_controls import application


def run(exe, pictures=None):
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
        with application(exe,root) as (proc, hwnd), sync_playwright() as pw:
            browser = pw.chromium.connect_over_cdp(wait(endpoint,"page inspector"))
            context = browser.contexts[0]
            page = wait(lambda: next(iter(context.pages),None),"page")
            page.emulate_media(color_scheme="dark")
            def fixture(route):
                if route.request.url.endswith("/transparent"):
                    route.fulfill(content_type="text/html",body="""<!doctype html><html lang="en">
                        <title>Consent fixture</title><style>
                        body{color:#202124;font:16px system-ui}main{max-width:540px;margin:60px auto;padding:32px;border:1px solid silver}
                        a{color:#1658b7}</style><main><h1>Before you continue</h1>
                        <p>Review how this site uses cookies and choose your preferences.</p>
                        <a href="#details">Cookie details</a></main></html>""")
                    return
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
            page.goto("https://www.original.example.test/transparent")
            page.wait_for_function("window.__officeDusk?.state().native === false")
            assert page.evaluate("matchMedia('(prefers-color-scheme:dark)').matches")
            if pictures:
                pictures.mkdir(parents=True,exist_ok=True)
                page.locator("main").screenshot(path=pictures/"consent-fixture.png")
            image=Image.open(io.BytesIO(page.screenshot())).convert("RGB")
            surface=image.getpixel((15,15))
            assert min(surface)>=230,surface
            edit=shortcut(hwnd,"L",lambda:next(iter(windows(proc.pid,"Edit",hwnd)),None))
            user.SendMessageW(edit,0x0c,0,">Capture area or element")
            user.PostMessageW(edit,0x100,13,1)
            hint=page.get_by_role("note",name="Capture area instructions")
            hint.wait_for()
            colours=[]
            for theme in ["light","dark"]:
                page.emulate_media(color_scheme=theme)
                ink,background=hint.evaluate("n=>[getComputedStyle(n).color,getComputedStyle(n).backgroundColor]")
                if pictures:
                    hint.screenshot(path=pictures/f"hint-{theme}.png")
                colours.append((ink,background))
                assert ink!=background,(theme,ink,background)
            assert colours[0][0]!=colours[1][0] and colours[0][1]!=colours[1][1],colours
            page.emulate_media(forced_colors="active")
            assert hint.evaluate("n=>getComputedStyle(n).color!==getComputedStyle(n).backgroundColor")
            page.keyboard.press("Escape")
            hint.wait_for(state="detached")
            page.emulate_media(forced_colors="none",color_scheme="dark")
            page.goto("https://day.example.test/")
            page.wait_for_function("window.__officeDusk?.state().mode==='colours'")
            page.emulate_media(forced_colors="active")
            page.wait_for_function("window.__officeDusk?.state().mode==='none'")
            page.emulate_media(forced_colors="none")
            page.wait_for_function("window.__officeDusk?.state().mode==='colours'")
            page.goto("https://www.original.example.test/")
            page.wait_for_function("window.__officeDusk?.state().native === false")
            assert page.evaluate("__officeDusk.state().mode")=="none"
        return {"light_page_uses_colour_rules":True,"native_dark_page_is_preserved":True,"site_exception_applies_to_www_alias":True,
                "transparent_consent_canvas_rgb":surface,"capture_hint_light_and_dark":colours,"forced_colours_change_while_open":True}

if __name__ == "__main__":
    import argparse
    parser=argparse.ArgumentParser()
    parser.add_argument("exe",type=Path)
    parser.add_argument("--pictures",type=Path)
    args=parser.parse_args()
    print(json.dumps(run(str(args.exe.resolve()),args.pictures)))
