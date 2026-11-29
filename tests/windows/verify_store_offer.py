"""Exercise listing offers and installed extension controls in a disposable WebView2 profile.

The listing HTML is intercepted in this profile to test two versions of Store markup.
Package bytes come from Google's real service and pass the regular signature and consent checks.
"""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import tempfile
import time
import urllib.request

from playwright.sync_api import sync_playwright
from verify_link_preview import wait, windows, user

ID = "ddkjiahejlhfcafbddmgiahcphecmpfh"
LISTING = "https://chromewebstore.google.com/detail/fixture/" + ID

def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    checks = {}
    with socket.socket() as address:
        address.bind(("127.0.0.1", 0))
        port = address.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="Aeris-Store-", ignore_cleanup_errors=True) as tmp:
        data = Path(tmp) / "AerisPrototype"
        data.mkdir()
        with sqlite3.connect(data / "library.sqlite") as db:
            db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"active":0,"tabs":[{"url":"aeris://scroll"}],"control_density":"Standard"})])
        db.close()
        env = dict(os.environ, LOCALAPPDATA=tmp, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-port={port} --remote-debugging-address=127.0.0.1")
        proc = subprocess.Popen([str(exe)], env=env,stdout=sys.stderr,stderr=sys.stderr)
        try:
            hwnd = wait(lambda: next(iter(windows(proc.pid,"AerisPrototypeWindow")),None), "browser window")
            def endpoint():
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as reply:
                        return json.load(reply)["webSocketDebuggerUrl"]
                except OSError:
                    return None
            def owned_dialog(title):
                for dialog in windows(proc.pid, "#32770"):
                    buffer = ctypes.create_unicode_buffer(180)
                    user.GetWindowTextW(dialog,buffer,len(buffer))
                    if buffer.value==title:return dialog
            def choose_consent(yes):
                dialog=wait(lambda:owned_dialog("Install signed extension"),"signed extension review")
                labels=[]
                for child in windows(proc.pid,"Static",dialog):
                    buffer=ctypes.create_unicode_buffer(2048)
                    user.GetWindowTextW(child,buffer,len(buffer))
                    labels.append(buffer.value)
                assert any(ID in label and "Requested capabilities" in label for label in labels),labels
                user.PostMessageW(dialog,0x111,6 if yes else 7,user.GetDlgItem(dialog,6 if yes else 7))
                wait(lambda:not owned_dialog("Install signed extension"),"consent returned")
            def offer():
                return user.GetDlgItem(hwnd,0x75a)
            def visible():
                return user.IsWindowVisible(offer())!=0
            def click(x,y):
                d=user.GetDpiForWindow(hwnd)/96
                coords=(round(y*d)<<16)|round(x*d)
                user.PostMessageW(hwnd,0x201,1,coords)
                user.PostMessageW(hwnd,0x202,0,coords)
            with sync_playwright() as play:
                browser=play.chromium.connect_over_cdp(wait(endpoint,"WebView2 debugger"))
                context=browser.contexts[0]
                page=wait(lambda:next(iter(context.pages),None),"regular tab")
                page.wait_for_load_state("domcontentloaded")
                doc="""<title>Store fixture</title><main><h1>Fixture</h1></main>"""
                context.route("https://chromewebstore.google.com/**",lambda route:route.fulfill(content_type="text/html",body=doc))
                context.route("https://example.test/**",lambda route:route.fulfill(content_type="text/html",body=doc))
                page.goto("https://example.test/detail/fixture/"+ID)
                time.sleep(1)
                assert not visible()
                checks["unrelated_host_has_no_offer"]=True
                page.goto(LISTING)
                wait(visible,"native fallback for unfamiliar markup")
                checks["official_listing_without_button_has_native_offer"]=True
                page.evaluate("""() => {const b=document.createElement('button');b.textContent='Add to Chrome';b.disabled=true;document.querySelector('main').append(b)}""")
                cta=page.get_by_role("button",name="Add to Silune",exact=True)
                cta.wait_for()
                wait(lambda:not visible(),"one visible offer")
                checks["late_listing_button_replaced_and_fallback_hidden"]=True
                cta.evaluate("button=>button.click()")
                time.sleep(1)
                assert not owned_dialog("Install signed extension")
                cta.click()
                choose_consent(False)
                cta.wait_for()
                wait(lambda:cta.is_enabled(),"offer available after declining")
                checks["in_page_offer_reviews_identity_and_decline_reenables"]=True
                page.locator("main").evaluate("node=>node.replaceChildren()")
                wait(visible,"fallback returns after markup change")
                user.PostMessageW(offer(),0xf5,0,0)
                choose_consent(True)
                wait(lambda:not visible(),"installed extension suppresses fallback")
                page.evaluate("""() => {const b=document.createElement('button');b.textContent='Add to Chrome';b.disabled=true;document.querySelector('main').append(b)}""")
                added=page.get_by_role("button",name="Added to Silune",exact=True)
                added.wait_for()
                assert added.is_disabled()
                checks["native_offer_installs_signed_crx_and_listing_marks_added"]=True
                # The extension appears directly in Settings. Operate its own action menu.
                box=wintypes.RECT()
                user.GetClientRect(hwnd,ctypes.byref(box))
                scale=user.GetDpiForWindow(hwnd)/96
                click(25,box.bottom/scale-24)
                time.sleep(.4)
                click(265,406)
                time.sleep(.8)
                def menu():
                    click(580,142+4.5*48)
                    return wait(lambda:next(iter(windows(proc.pid,"#32768")),None),"extension row menu")
                def select(item):
                    popup=menu();handle=user.SendMessageW(popup,0x1e1,0,0)
                    labels=[]
                    for i in range(user.GetMenuItemCount(handle)):
                        buff=ctypes.create_unicode_buffer(120)
                        user.GetMenuStringW(handle,i,buff,len(buff),0x400)
                        labels.append(buff.value)
                    assert item in labels,(item,labels)
                    user.SendMessageW(popup,0x1e5,labels.index(item),0)
                    user.PostMessageW(hwnd,0x100,13,1)
                    wait(lambda:not windows(proc.pid,"#32768"),"row command returned")
                    time.sleep(.6)
                click(box.right/scale-65,142+4.5*48)
                time.sleep(2)
                assert not windows(proc.pid,"#32768"),("toggle opened menu",box.right,scale)
                select("Turn on")
                checks["installed_row_toggles_extension_in_current_profile"]=True
                select("Remove extension")
                confirm=wait(lambda:owned_dialog("Remove extension"),"remove confirmation")
                user.PostMessageW(confirm,0x111,6,user.GetDlgItem(confirm,6))
                wait(lambda:not owned_dialog("Remove extension"),"removal accepted")
                click(25,box.bottom/scale-24)
                cta.wait_for()
                assert cta.is_enabled()
                checks["removal_from_installed_row_restores_listing_action"]=True
            return checks
        finally:
            if proc.poll() is None:
                for h in windows(proc.pid,"AerisPrototypeWindow"):user.PostMessageW(h,0x10,0,0)
                try:proc.wait(4)
                except subprocess.TimeoutExpired:proc.terminate();proc.wait()

if __name__=="__main__":
    result=verify(Path(sys.argv[1]).resolve())
    print(json.dumps(result,indent=2))
