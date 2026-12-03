"""Exercise trusted page gestures in a disposable WebView2 data directory."""
import json
import os
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from playwright.sync_api import sync_playwright
from verify_link_preview import wait, windows, user
from verify_address_line import value
from verify_browser_controls import chord

class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        html="<!doctype html><title>Swipe fixture</title>"+("<style>body{width:2800px}</style>" if self.path=="/wide" else "")+ "".join(f"<a target=_blank id={name} href=/{name}>{name}</a> " for name in ["child","wide","history"])
        html += """<button id="popup" aria-haspopup="dialog" onclick="window.open('/sized','fixture','width=420,height=350')">Open sized page</button>"""
        html=html.encode()
        self.send_response(200);self.send_header("Content-Type","text/html");self.end_headers();self.wfile.write(html)
    def log_message(self,*args): pass

def run(exe, *, apply_arc=False):
    server=ThreadingHTTPServer(("127.0.0.1",0),Fixture)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="Aeris-Swipe-",ignore_cleanup_errors=True) as tmp:
            data=Path(tmp)/"AerisPrototype";data.mkdir()
            origin=f"http://127.0.0.1:{server.server_port}"
            with sqlite3.connect(data/"library.sqlite") as db:
                db.executescript("CREATE TABLE workspace_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);")
                db.executescript("CREATE TABLE browser_options(name TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO browser_options VALUES('site_popups',0);")
                if apply_arc:
                    db.execute("INSERT INTO workspace_settings VALUES('tabs.swipeBackCloses',0)")
                db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"active":0,"backspace_back":True,"tabs":[{"url":origin+"/home" ,"pinned":True}]})])
            db.close()
            with socket.socket() as sock:
                sock.bind(("127.0.0.1",0));port=sock.getsockname()[1]
            env=dict(os.environ,LOCALAPPDATA=tmp,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
            proc=subprocess.Popen([str(exe)],env=env)
            try:
                hwnd=wait(lambda:next(iter(windows(proc.pid,"AerisPrototypeWindow")),None),"fixture window")
                def endpoint():
                    try:
                        with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as f:return json.load(f)["webSocketDebuggerUrl"]
                    except OSError:return None
                with sync_playwright() as play:
                    ctx=play.chromium.connect_over_cdp(wait(endpoint,"WebView2 debugger")).contexts[0]
                    def page(path):
                        if ctx.pages:ctx.pages[0].wait_for_timeout(50)
                        return next((p for p in ctx.pages if p.url==origin+path),None)
                    original=wait(lambda:page("/home"),"pin home")
                    def armed(p):
                        return p.evaluate("Boolean(window[Symbol.for('aeris.backSwipe')] && !window[Symbol.for('aeris.backSwipe')].signal.aborted)")
                    def wheel(p):
                        cdp=ctx.new_cdp_session(p)
                        cdp.send("Input.dispatchMouseEvent",{"type":"mouseWheel","x":170,"y":100,"deltaX":-190,"deltaY":0})

                    if apply_arc:
                        field = user.GetDlgItem(hwnd, 380)
                        chord(hwnd, 0xbc, lambda: user.IsWindowVisible(field))
                        user.SendMessageW(field, 0x0c, 0, "Set up like Arc")
                        user.PostMessageW(field, 0x100, 13, 1)
                        wait(lambda: value(field) == "", "Arc setting focused")
                        user.PostMessageW(hwnd, 0x100, 13, 1)
                        with sqlite3.connect(data/"library.sqlite") as db:
                            wait(lambda: db.execute("SELECT value FROM workspace_settings WHERE key='tabs.swipeBackCloses'").fetchone()==(1,),"Arc preset enables swipe back")
                        chord(hwnd, 0xbc, lambda: not user.IsWindowVisible(field))
                    assert not armed(original)
                    wheel(original)
                    original.wait_for_timeout(300)
                    assert page("/home")

                    def open_link(name, source=original):
                        source.locator("#" + name).click()
                        child = wait(lambda: page("/" + name), "opened " + name)
                        wait(lambda: armed(child), "swipe armed " + name)
                        return child

                    child = open_link("child")
                    child.evaluate("""() => {
                        const list = document.createElement('div');
                        list.id = 'choice-list';
                        list.tabIndex = 0;
                        list.setAttribute('role', 'listbox');
                        list.style.cssText = 'position:fixed;inset:60px auto auto 80px;width:220px;height:140px;overflow:auto;overscroll-behavior:contain';
                        for (let index = 0; index < 40; index++) {
                            const option = document.createElement('div');
                            option.setAttribute('role', 'option');
                            option.textContent = 'Choice ' + index;
                            list.append(option);
                        }
                        document.body.append(list);
                    }""")
                    child.mouse.move(170, 100)
                    child.mouse.wheel(0, 160)
                    child.wait_for_function("document.querySelector('#choice-list').scrollTop > 0")
                    wheel(child)
                    child.wait_for_timeout(220)
                    assert not child.is_closed() and child.evaluate("scrollY") == 0
                    child.evaluate("history.pushState({}, '', '#step')")
                    wait(
                        lambda: not armed(child),
                        "same-document history takes precedence",
                    )
                    child.locator("#choice-list").press("Backspace")
                    child.wait_for_timeout(180)
                    assert child.url.endswith("#step")
                    child.locator("#choice-list").evaluate("element => element.remove()")
                    child.go_back()
                    wait(lambda: armed(child), "original entry rearmed")
                    cdp = ctx.new_cdp_session(child)
                    for event in ("mousePressed", "mouseReleased"):
                        cdp.send(
                            "Input.dispatchMouseEvent",
                            {
                                "type": event,
                                "x": 120,
                                "y": 100,
                                "button": "back",
                                "clickCount": 1,
                            },
                        )
                    child.wait_for_timeout(200)
                    assert page("/child") and armed(child)
                    wheel(child)
                    wait(
                        lambda: page("/child") is None, "back gesture closed child tab"
                    )
                    touch = open_link("child")
                    touch_cdp = ctx.new_cdp_session(touch)
                    touch_cdp.send(
                        "Emulation.setTouchEmulationEnabled",
                        {"enabled": True, "maxTouchPoints": 1},
                    )
                    for kind, x in [
                        ("touchStart", 8),
                        ("touchMove", 40),
                        ("touchMove", 110),
                        ("touchMove", 170),
                        ("touchEnd", 0),
                    ]:
                        touch_cdp.send(
                            "Input.dispatchTouchEvent",
                            {
                                "type": kind,
                                "touchPoints": ([] if not x else [{"x": x, "y": 100}]),
                            },
                        )
                    wait(
                        lambda: page("/child") is None,
                        "left-edge touch closed child tab",
                    )
                    original.locator("#popup").click()
                    sized = wait(
                        lambda: page("/sized"), "sized popup redirected to a tab"
                    )
                    sized.wait_for_load_state()
                    assert not armed(sized)
                    wheel(sized)
                    sized.wait_for_timeout(220)
                    assert page("/sized")
                    recent = open_link("child", sized)

                    def check_address(path):
                        def address_field():
                            return next(iter(windows(proc.pid, "Edit", hwnd)), None)

                        edit = chord(hwnd, ord("L"), address_field)
                        wait(
                            lambda: value(edit) == origin + path,
                            "native active tab " + path,
                        )
                        user.PostMessageW(edit, 0x100, 0x1B, 1)
                        wait(lambda: not address_field(), "closed address field")

                    def select_tab(number, path):
                        deadline = time.monotonic() + 0.2
                        chord(hwnd, ord(number), lambda: time.monotonic() >= deadline)
                        check_address(path)

                    def toggle_gesture(enabled):
                        field = user.GetDlgItem(hwnd, 380)
                        chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
                        user.SendMessageW(
                            field, 0x0C, 0, "Swipe back closes a tab opened by a link"
                        )
                        user.PostMessageW(field, 0x100, 13, 1)
                        wait(lambda: value(field) == "", "swipe setting focused")
                        user.PostMessageW(hwnd, 0x100, 0x20, 1)
                        wait(lambda: armed(recent) == enabled, "live swipe preference")
                        chord(hwnd, 0xBC, lambda: not user.IsWindowVisible(field))

                    toggle_gesture(False)
                    wheel(recent)
                    recent.wait_for_timeout(160)
                    assert page("/child")
                    toggle_gesture(True)
                    select_tab("1", "/home")
                    select_tab("3", "/child")
                    recent.wait_for_function(
                        "window[Symbol.for('aeris.backSwipe')]?.signal.aborted === false"
                    )
                    wheel(recent)
                    wait(
                        lambda: page("/child") is None,
                        "most recently viewed child closed",
                    )
                    check_address("/home")
                    select_tab("2", "/sized")
                    wide = open_link("wide", sized)
                    assert wide.evaluate(
                        "document.documentElement.scrollWidth>innerWidth"
                    )
                    wheel(wide)
                    wide.wait_for_timeout(350)
                    assert page("/wide")
                    wide.goto(origin + "/next")
                    wide.wait_for_timeout(500)
                    assert not armed(wide)
                    wheel(wide)
                    wide.wait_for_timeout(400)
                    assert not wide.is_closed()
                user.PostMessageW(hwnd, 0x10, 0, 0)
                assert proc.wait(10) == 0
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait()
    finally:
        server.shutdown()
        server.server_close()
    checks = {
        "link_tab_closes_on_back_gesture": True,
        "touchscreen_edge_swipe_closed_child": True,
        "horizontal_viewport_preserved": True,
        "custom_dropdown_scroll_preserved_without_closing_tab": True,
        "backspace_preserved_inside_listbox": True,
        "pinned_tab_preserved": True,
        "existing_navigation_history_preserved": True,
        "same_document_history_disarms_and_rearms": True,
        "mouse_back_does_not_close_the_tab": True,
        "sized_popup_in_tab_is_excluded": True,
    }
    checks.update(
        setting_changes_reach_open_child=True, gesture_returns_to_last_viewed_tab=True
    )
    return checks


if __name__ == "__main__":
    print(json.dumps(run(Path(sys.argv[1]).resolve())))
