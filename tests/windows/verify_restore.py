"""Verify lazy WebView creation and reopening a closed Split View tab."""
from collections import Counter
import ctypes
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
from threading import Event, Lock, Thread
import time
from urllib.parse import parse_qs, urlsplit

visits = Counter()
positions = {}
advance = Event()
lock = Lock()


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        uri = urlsplit(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        with lock:
            if uri.path == "/advance":
                if advance.is_set():
                    advance.clear()
                    self.wfile.write(b"go")
                return
            if uri.path == "/report":
                data = parse_qs(uri.query)
                positions[data["page"][0]] = (int(data["visit"][0]), int(data["y"][0]))
                return
            visits[uri.path] += 1
            n = visits[uri.path]
        html = f"""<!doctype html><title>{uri.path}</title><body style="height:8000px">
        <script>const visit={n};
        setInterval(async()=>{{
          if(document.visibilityState!=='visible')return;
          if(location.pathname==='/first' && (await (await fetch('/advance')).text())==='go') location.assign('/chapter');
          if(location.pathname==='/chapter' && visit===1 && !window.moved){{window.moved=true;scrollTo({{top:1540,behavior:'instant'}});}}
          await fetch('/report?'+new URLSearchParams({{page:location.pathname,visit,y:Math.round(scrollY)}}));
        }},150);</script>"""
        try:
            self.wfile.write(html.encode())
        except (ConnectionAbortedError, ConnectionResetError, BrokenPipeError):
            pass

    def log_message(self, *_):
        pass


def wait_for(predicate, reason):
    deadline = time.monotonic() + 16
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.1)
    raise AssertionError(f"{reason}: {dict(visits)}; {positions}")


def window(process, class_name="AerisPrototypeWindow"):
    handles = []
    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def find(hwnd, _):
        pid = ctypes.c_ulong()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        name = ctypes.create_unicode_buffer(128)
        user.GetClassNameW(hwnd, name, len(name))
        if pid.value == process.pid and name.value == class_name:
            handles.append(hwnd)
        return True
    user.EnumWindows(find, 0)
    return handles[0] if handles else None


def click(hwnd, x, y):
    scale = user.GetDpiForWindow(hwnd) / 96
    point = round(y * scale) << 16 | round(x * scale)
    assert user.PostMessageW(hwnd, 0x201, 1, point)
    assert user.PostMessageW(hwnd, 0x202, 0, point)


def reopen_from_tab_menu(process, hwnd):
    scale = user.GetDpiForWindow(hwnd) / 96
    point = round(65 * scale) << 16 | round(72 * scale)
    assert user.PostMessageW(hwnd, 0x205, 0, point)
    wait_for(lambda: window(process, "#32768"), "last tab's context menu")
    popup = window(process, "#32768")
    menu = user.SendMessageW(popup, 0x1e1, 0, 0)
    for index in range(user.GetMenuItemCount(menu)):
        item = ctypes.create_unicode_buffer(120)
        user.GetMenuStringW(menu, index, item, len(item), 0x400)
        if item.value.startswith("Reopen closed tab"):
            assert user.GetMenuState(menu, index, 0x400) & 3 == 0
            user.SendMessageW(popup, 0x1e5, index, 0)
            user.PostMessageW(hwnd, 0x100, 0x0d, 1)
            return
    raise AssertionError("Missing Reopen closed tab command")


def reopen_shortcut(hwnd, reopened):
    # Use the test window's input queue without sending keystrokes to the desktop.
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    receiver = user.GetWindowThreadProcessId(hwnd, None)
    if not user.AttachThreadInput(caller, receiver, True):
        raise OSError("Could not attach to the fixture window")
    old = (ctypes.c_ubyte * 256)()
    try:
        assert user.GetKeyboardState(old)
        keys = (ctypes.c_ubyte * 256).from_buffer_copy(old)
        for key in [0x11, 0x10, 0xa0, 0xa2]:
            keys[key] = 0x80
        assert user.SetKeyboardState(keys)
        assert user.PostMessageW(hwnd, 0x100, ord("T"), 1)
        wait_for(reopened, "Ctrl+Shift+T did not reopen the tab")
    finally:
        user.SetKeyboardState(old)
        user.AttachThreadInput(caller, receiver, False)


user = ctypes.windll.user32
user.SetProcessDPIAware()
exe = Path(sys.argv[1]).resolve()
server = ThreadingHTTPServer(("127.0.0.1", 0), Page)
Thread(target=server.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{server.server_port}"
try:
    with tempfile.TemporaryDirectory(prefix="Aeris-Restore-",ignore_cleanup_errors=True) as profile:
        root = Path(profile) / "AerisPrototype"
        root.mkdir()
        db = sqlite3.connect(root / "library.sqlite")
        db.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
        tabs = [
            {"url":base+"/pin","title":"Saved pin","pinned":True},
            {"url":base+"/sleep","title":"Sleeping page"},
            {"url":base+"/first","group":"Reference"},
            {"url":base+"/partner"},
        ]
        state={"tabs":tabs,"active":2,"space":1,"split":[2,3],"split_ratio":.63,"side_panel":base+"/panel"}
        db.execute("INSERT INTO session VALUES(1,?)",[json.dumps(state)])
        db.commit()
        startup=subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        app=subprocess.Popen([exe],env=dict(os.environ,LOCALAPPDATA=profile),startupinfo=startup)
        try:
            wait_for(lambda: all(visits[p] for p in ["/first","/partner","/panel"]),"visible pages at launch")
            time.sleep(1)
            assert visits["/sleep"] == visits["/pin"] == 0, "Background WebViews loaded at startup"
            hwnd=window(app)
            click(hwnd,75,105)
            wait_for(lambda: visits["/sleep"]==1,"sleeping row selection")
            assert visits["/pin"]==0
            click(hwnd,27,68)
            wait_for(lambda: visits["/pin"]==1,"sleeping pin selection")
            click(hwnd,75,165)
            advance.set()
            wait_for(lambda: positions.get("/chapter")== (1,1540),"first reading position")
            time.sleep(2)
            click(hwnd,210,165)
            time.sleep(.5)
            reopen_shortcut(hwnd,lambda:visits["/chapter"]>=2)
            wait_for(lambda: positions.get("/chapter")== (2,1540),"reopened reading position")
            click(hwnd,105,24)
            wait_for(lambda: visits["/first"]>=2,"back after reopening")
            click(hwnd,134,24)
            wait_for(lambda: visits["/chapter"]>=3,"forward after reopening")
        finally:
            hwnd=window(app)
            if hwnd: user.PostMessageW(hwnd,0x10,0,0)
            assert app.wait(timeout=20)==0
        saved=json.loads(db.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
        db.close()
        assert saved["active"]==2 and saved["split"]==[2,3] and abs(saved["split_ratio"]-.63)<.00001, (saved["active"],saved["split"],saved["split_ratio"])
        assert saved["tabs"][2]["url"]==base+"/chapter" and saved["tabs"][2]["group"]=="Reference"
        other = Path(profile) / "last-tab"
        store = other / "AerisPrototype"
        store.mkdir(parents=True)
        last = sqlite3.connect(store / "library.sqlite")
        last.execute("CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL)")
        last.execute("INSERT INTO session VALUES(1,?)",[json.dumps({"tabs":[{"url":base+"/only"}],"active":0})])
        last.commit()
        app = subprocess.Popen([exe],env=dict(os.environ,LOCALAPPDATA=str(other)),startupinfo=startup)
        try:
            wait_for(lambda:positions.get("/only")== (1,0),"last tab loaded")
            hwnd = window(app)
            click(hwnd,210,65)
            time.sleep(.6)
            reopen_from_tab_menu(app, hwnd)
            wait_for(lambda:positions.get("/only")== (2,0),"reopened from empty window")
        finally:
            hwnd = window(app)
            if hwnd:user.PostMessageW(hwnd,0x10,0,0)
            assert app.wait(timeout=20)==0
        restored=json.loads(last.execute("SELECT state FROM session WHERE id=1").fetchone()[0])
        last.close()
        assert [t["url"] for t in restored["tabs"]]==[base+"/only"]
        print(json.dumps({
            "background_tabs_and_pins_sleep_on_launch":True,
            "visible_split_and_side_panel_loaded":True,
            "selecting_row_and_pin_loads_once":True,
            "shortcut_restores_group_index_split_and_focus":True,
            "reopened_tab_preserves_back_forward_and_reading_position":True,
            "reopening_last_tab_replaces_untouched_new_tab":True,
        }))
finally:
    server.shutdown()
