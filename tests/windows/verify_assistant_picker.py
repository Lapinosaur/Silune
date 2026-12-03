"""Verify assistant choices, menu artwork, active state and the saved default."""
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import socket
import sqlite3
import sys
import tempfile
from unittest.mock import patch

import win32gui
from playwright.sync_api import sync_playwright
from verify_browser_controls import application
from verify_link_preview import user, wait, windows
from verify_native_bubbles import snapshot
from verify_profile_clearing import menu as choose
from verify_windows_setup import endpoint


def verify(exe, screenshot=None):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root, sync_playwright() as pw:
        data=Path(root)/"AerisPrototype"
        data.mkdir()
        database=data/"library.sqlite"
        with sqlite3.connect(database) as db:
            db.executescript("""
                CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL);
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('welcome_complete',1),('updates.schedule',0),('panel.assistant',0);
                CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO visual_preferences VALUES('look.system',0),('sidebar.doorsUp',0),('address.shown',0);
            """)
            db.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"side_width":260,"dark":True,"tabs":[{"url":"aeris://scroll"}]})])
        with socket.socket() as sock:
            sock.bind(("127.0.0.1",0))
            port=sock.getsockname()[1]
        args=f"--remote-debugging-port={port} --proxy-server=http://127.0.0.1:1"
        with patch.dict(os.environ,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=args),application(exe,root) as (proc,hwnd):
            context=pw.chromium.connect_over_cdp(wait(lambda:endpoint(port),"WebView2")).contexts[0]
            context.route("https://gemini.google.com/**",lambda r:r.fulfill(content_type="text/html",body="<title>Test assistant</title>"))
            dpi=user.GetDpiForWindow(hwnd)/96
            y=win32gui.GetClientRect(hwnd)[3]-round(26*dpi)
            # With default footer controls, right-clicking the sixth button opens the side panel picker.
            point=round((10+5.5*34)*dpi)|(y<<16)

            def open_footer():
                user.PostMessageW(hwnd,0x205,0,point)
                return wait(lambda:next(iter(windows(proc.pid,"#32768")),None),"assistant picker")

            def states(popup, verify_icons=False):
                handle=user.SendMessageW(popup,0x1e1,0,0)
                image=snapshot(popup,client_only=False)
                left,top,_,_=win32gui.GetWindowRect(popup)
                names={}
                masks=set()
                for pos in range(user.GetMenuItemCount(handle)):
                    buf=ctypes.create_unicode_buffer(128)
                    user.GetMenuStringW(handle,pos,buf,len(buf),0x400)
                    if not buf.value: continue
                    name,*badge=buf.value.split("\t")
                    badge=[suffix.lstrip("\u2605 ") for suffix in badge]
                    names[name]=(badge,user.GetMenuState(handle,pos,0x400)&8!=0)
                    if verify_icons and name in ("ChatGPT","Gemini","Claude","Perplexity","Bookmarks"):
                        box=wintypes.RECT()
                        assert user.GetMenuItemRect(0,handle,pos,ctypes.byref(box))
                        x=box.left-left+round(35*dpi)
                        y=(box.top+box.bottom)//2-top
                        patch=image.crop((x,y-round(8*dpi),x+round(26*dpi),y+round(8*dpi)))
                        assert len(patch.getcolors(patch.width*patch.height))>2,(name,"missing artwork")
                        masks.add(patch.tobytes())
                if verify_icons: assert len(masks)==5,"each provider needs its own logo"
                return names,image

            popup=open_footer()
            names,_=states(popup)
            assert names["ChatGPT"]==(["Default"],False),names
            choose(proc.pid,hwnd,"Gemini")
            def opened():
                context.browser.version
                return next((p for p in context.pages if p.title()=="Test assistant"),None)
            panel=wait(opened,"selected provider opens its page")
            assert panel.url=="https://gemini.google.com/app"
            popup=open_footer()
            names,image=states(popup,True)
            assert names["Gemini"]==([],True) and names["ChatGPT"]==(["Default"],False),names
            if screenshot: image.save(screenshot)
            choose(proc.pid,hwnd,"Change default assistant")
            choose(proc.pid,hwnd,"No assistant")
            with sqlite3.connect(database) as db:
                wait(lambda:db.execute("SELECT value FROM desktop_settings WHERE key='panel.assistant'").fetchone()==(4,),"default saved")
            names,_=states(open_footer())
            assert names["Bookmarks"]==(["Default"],False) and names["Gemini"]==([],True),names
            choose(proc.pid,hwnd,"Bookmarks")
            wait(lambda:any(p.title()=="Bookmarks" for p in context.pages),"Bookmarks opens")
            names,_=states(open_footer())
            assert names["Bookmarks"]==(["Default"],True),names
            choose(proc.pid,hwnd,"Close side panel")
            wait(lambda:not windows(proc.pid,"#32768"),"closed picker")
    return {"chosen_provider_opened":True,"default_and_open_are_independent":True,"five_distinct_logos":True,"bookmarks_opt_out":True}


if __name__=="__main__":
    print(json.dumps(verify(Path(sys.argv[1]).resolve(),Path(sys.argv[2]) if len(sys.argv)>2 else None)))
