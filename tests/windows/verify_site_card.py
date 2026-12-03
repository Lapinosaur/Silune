"""Exercise the native site card on a local page without accessing a media device."""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import sqlite3
import sys
import tempfile
import threading
from verify_browser_controls import application, chord
from verify_link_preview import wait, user, windows
from verify_profile_clearing import menu
from verify_extension_actions import install_fixtures, labels

def run(exe):
    seen={}
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.send_header('Content-Type','text/html')
            self.end_headers()
            self.wfile.write(b"""<title>Site card fixture</title><script>
            setInterval(async()=>{let value={}; for(const name of ['camera','microphone','geolocation','notifications']){
                value[name]=(await navigator.permissions.query({name})).state;}
                value.path=location.pathname;value.ratio=devicePixelRatio;
                value.extensionRan=document.documentElement.hasAttribute('data-fixture-access');
                await fetch('/check',{method:'POST',body:JSON.stringify(value)});},200)
            </script>""")
        def do_POST(self):
            seen.update(json.loads(self.rfile.read(int(self.headers['Content-Length']))))
            self.send_response(204)
            self.end_headers()
        def log_message(self,*_):pass
    server=ThreadingHTTPServer(('127.0.0.1',0),Handler)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    checks={}
    try:
        with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as root:
            data=Path(root)/'AerisPrototype';data.mkdir()
            url=f'http://127.0.0.1:{server.server_port}/'
            with sqlite3.connect(data/'library.sqlite') as db:
                db.execute('CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)')
                db.execute('INSERT INTO session VALUES(1,?)',[json.dumps({'active':0,'tabs':[{'url':url}]})])
            db.close()
            with application(exe,root) as (app,hwnd):
                wait(lambda:seen.get('ratio'),'document')
                scale=user.GetDpiForWindow(hwnd)/96
                def card():
                    point=round(65*scale)<<16 | round(72*scale)
                    user.PostMessageW(hwnd,0x205,0,point)
                    menu(app.pid,hwnd,'Site information')
                card()
                assert menu(app.pid,hwnd,'Copy address',choose=False)
                assert not menu(app.pid,hwnd,'Extensions on this site',choose=False)
                from verify_menu_tree import rounded
                rounded(windows(app.pid,"#32768")[0])
                user.PostMessageW(hwnd,0x1f,0,0)
                wait(lambda: not windows(app.pid,"#32768"), "site menu closed")
                def select(choice):
                    card()
                    menu(app.pid,hwnd,choice)
                fixture = Path(root) / "Fixture Access"
                fixture.mkdir()
                (fixture / "manifest.json").write_text(json.dumps({
                    "manifest_version": 3, "name": fixture.name, "version": "1",
                    "permissions": ["activeTab"], "action": {},
                    "background": {"service_worker": "worker.js"},
                    "host_permissions": ["http://127.0.0.1/*"],
                    "content_scripts": [{"matches": ["http://127.0.0.1/*"],
                                         "js": ["mark.js"], "run_at": "document_end"}],
                }), encoding="utf-8")
                (fixture / "worker.js").write_text("chrome.action.onClicked.addListener(() => {});", encoding="utf-8")
                (fixture / "mark.js").write_text("document.documentElement.dataset.fixtureAccess = 'yes';", encoding="utf-8")
                install_fixtures(hwnd, app.pid, [fixture], on_click=True)
                def check_page_access(path, expected):
                    edit = chord(hwnd, ord("L"), lambda: next(iter(windows(app.pid, "Edit", hwnd)), None))
                    user.SendMessageW(edit, 0x0c, 0, url + path)
                    user.PostMessageW(edit, 0x100, 13, 1)
                    wait(lambda: seen.get("path") == "/" + path and seen.get("extensionRan") is expected,
                         f"content script access on /{path}")
                check_page_access("before-grant", False)
                def site_extensions():
                    card()
                    assert menu(app.pid, hwnd, "Extensions on this site", choose=False)
                    popup = windows(app.pid, "#32768")[0]
                    user.PostMessageW(popup, 0x102, ord("e"), 1)
                site_extensions()
                menu(app.pid, hwnd, fixture.name + " · On click")
                menu(app.pid, hwnd, "All requested sites")
                def saved_scope():
                    with sqlite3.connect(data / "library.sqlite") as db:
                        return db.execute("SELECT sites FROM extension_access").fetchone()
                wait(lambda: saved_scope() == ("<all_requested>",), "site scope saved")
                check_page_access("after-grant", True)
                site_extensions()
                menu(app.pid, hwnd, fixture.name + " · All requested sites")
                menu(app.pid, hwnd, "On click")
                wait(lambda: saved_scope() == ("",), "on-click access restored")
                check_page_access("after-revoke", False)
                checks["site_extension_access_keyboard_and_restore"] = True
                for cat,name in [('Camera','camera'),('Microphone','microphone'),('Location','geolocation'),('Notifications','notifications')]:
                    for label,state in [('Block','denied'),('Allow','granted'),('Ask','prompt')]:
                        select('Site permissions')
                        menu(app.pid,hwnd,cat)
                        menu(app.pid,hwnd,label)
                        wait(lambda:seen.get(name)==state,name+' '+state)
                    checks[name+'_deny_allow_ask']=True
                base=seen['ratio']
                for label,ratio in [('Zoom in',base*1.1),('Zoom out',base),('Zoom out',base/1.1),('Reset to',base)]:
                    select('Zoom')
                    menu(app.pid,hwnd,label)
                    wait(lambda:abs(seen['ratio']-ratio)<.02,'zoom '+label)
                checks['site_card_zoom_in_out_and_reset']=True
                select('Print page')
                import ctypes
                from ctypes import wintypes
                def print_dialog():
                    found=[]
                    @ctypes.WINFUNCTYPE(wintypes.BOOL,wintypes.HWND,wintypes.LPARAM)
                    def each(h,_):
                        title=ctypes.create_unicode_buffer(160); user.GetWindowTextW(h,title,160)
                        if user.IsWindowVisible(h) and title.value.strip().lower() in ("print","imprimer"):
                            found.append(h)
                        return True
                    user.EnumWindows(each,0)
                    return next(iter(found),None)
                dialog=wait(print_dialog,'system print dialog')
                user.PostMessageW(dialog,0x10,0,0)
                wait(lambda:not print_dialog(),'cancelled print dialog')
                checks['system_print_dialog_opens_and_cancels']=True
                select('Mute tab')
                select('Unmute tab')
                checks['mute_and_unmute_from_site_card']=True
                with sqlite3.connect(data/'library.sqlite') as db:
                    db.execute("INSERT OR REPLACE INTO browser_options VALUES('notifications',0)")
                db.close()
                import time
                time.sleep(2)
                select('Site permissions')
                menu(app.pid,hwnd,'Notifications')
                assert not menu(app.pid,hwnd,'Allow',False)
                assert not menu(app.pid,hwnd,'Notifications are off',False)
                user.PostMessageW(hwnd,0x100,27,1)
                checks['global_notifications_off_disables_site_allow']=True
            seen.clear()
            with application(exe,root,"--private","--open",url+"private") as (app,hwnd):
                wait(lambda:seen.get("path")=="/private","private document")
                time.sleep(.6)
                card()
                assert not any("Extensions on this site" in item
                               for item in labels(windows(app.pid, "#32768")[0]))
                menu(app.pid,hwnd,"Site permissions")
                assert not menu(app.pid,hwnd,"Permissions are not saved",False)
                user.PostMessageW(hwnd,0x100,27,1)
                checks["private_site_card_excludes_persistent_choices"]=True
    finally:
        server.shutdown();server.server_close()
    return checks
if __name__=='__main__':print(json.dumps(run(str(Path(sys.argv[1]).resolve()))))
