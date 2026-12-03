"""Check the release action on an isolated installation and local profile."""
import ctypes
from ctypes import wintypes
import hashlib
import json
from pathlib import Path
import shutil
import sqlite3
import sys
import tempfile

from verify_address_line import value
from verify_browser_controls import application, chord
from verify_link_preview import user, wait, windows
from verify_profile_clearing import menu


def run(source):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        folder = Path(tmp)
        exe = folder / "Silune.exe"
        shutil.copyfile(source, exe)
        cache = folder / ".silune-update"
        cache.mkdir()
        shutil.copyfile(exe, cache / "pending.exe")
        digest = hashlib.sha256(exe.read_bytes()).hexdigest()
        data = folder / "profile" / "AerisPrototype"
        data.mkdir(parents=True)
        dbpath = data / "library.sqlite"
        with sqlite3.connect(dbpath) as db:
            db.executescript("""
                CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL);
                INSERT INTO desktop_settings VALUES('updates.automatic',0);
                CREATE TABLE portable_update_stage(installation TEXT PRIMARY KEY COLLATE NOCASE,
                                                   tag TEXT NOT NULL,sha256 TEXT NOT NULL);
            """)
        db.close()

        def stage(tag):
            with sqlite3.connect(dbpath) as db:
                db.execute("INSERT OR REPLACE INTO portable_update_stage VALUES(?,?,?)", (str(exe), tag, digest))
            db.close()

        def button(hwnd):
            return user.GetDlgItem(hwnd, 0x75b)

        def caption(hwnd):
            name = ctypes.create_unicode_buffer(160)
            user.GetWindowTextW(hwnd, name, len(name))
            return name.value

        def rect(hwnd):
            r = wintypes.RECT()
            assert user.GetWindowRect(hwnd, ctypes.byref(r))
            return r

        measured = {}
        def origin(hwnd):
            pt = wintypes.POINT()
            assert user.ClientToScreen(hwnd, ctypes.byref(pt))
            return pt

        def hit(hwnd, x, y):
            # WM_NCHITTEST uses screen pixels even for a per-monitor-aware process.
            pos = (int(x) & 0xffff) | ((int(y) & 0xffff) << 16)
            return user.SendMessageW(hwnd, 0x84, 0, pos)

        def navigation(hwnd, child, name, start, width, count=3, top=12):
            scale = user.GetDpiForWindow(hwnd) / 96
            r, zero = rect(child), origin(hwnd)
            if not (abs((r.left-zero.x)/scale - (start + width*count)) <= 1
                    and abs((r.top-zero.y)/scale - top) <= 1
                    and abs((r.right-r.left)/scale - width) <= 1
                    and abs((r.bottom-r.top)/scale - 28) <= 1):
                return False
            center_y = (r.top+r.bottom)//2
            assert hit(hwnd, (r.left+r.right)//2, center_y) == 1
            for i in range(count):
                assert hit(hwnd, zero.x+(start+(i+.5)*width)*scale, center_y) == 1
            measured[name] = {"left_dip":round((r.left-zero.x)/scale,1), "top_dip":round((r.top-zero.y)/scale,1),
                              "width_dip":round((r.right-r.left)/scale,1), "height_dip":round((r.bottom-r.top)/scale,1),
                              "monitor_dpi":round(scale*96)}
            return True

        def no_update_gap(hwnd):
            scale = user.GetDpiForWindow(hwnd)/96
            zero = origin(hwnd)
            # Only three visible buttons consume the default navigation row.
            return (hit(hwnd, zero.x+151*scale, zero.y+26*scale) == 1 and
                    hit(hwnd, zero.x+181*scale, zero.y+26*scale) == 2)

        def open_browser(*args):
            return application(exe, str(data.parent), *args)

        with open_browser("--open-full", "http://127.0.0.1:9/") as (_, hwnd):
            child = wait(lambda: button(hwnd), "update control")
            assert not user.IsWindowVisible(child)
            wait(lambda: no_update_gap(hwnd), "drag beside Reload without an update")
        stage("v9.0.0")
        with open_browser("--open-full", "http://127.0.0.1:9/") as (proc, hwnd):
            child = wait(lambda: button(hwnd) if user.IsWindowVisible(button(hwnd)) else 0, "staged release")
            assert "Restart to update" in caption(child) and "v9.0.0" in caption(child)
            assert user.SendMessageW(child, 0x87, 0, 0) & 0x2000  # WM_GETDLGCODE / DLGC_BUTTON
            wait(lambda: navigation(hwnd,child,"sidebar",76,30), "beside Reload")
            user.SetWindowPos(hwnd, 0, 80, 80, 920, 680, 0x14)
            wait(lambda: navigation(hwnd,child,"resized",76,30), "beside Reload after resize")
            # Deliver Win32's per-monitor transition to this disposable window, including
            # its suggested bounds. Read back the native child after each layout pass.
            parent = rect(hwnd)
            original_dpi = user.GetDpiForWindow(hwnd)
            dpi_sizes = {}
            try:
                for dpi in (120, 144, 192):
                    user.SendMessageW(hwnd, 0x02E0, dpi | dpi << 16, ctypes.byref(parent))
                    actual = rect(child)
                    pixels = lambda dip: int(dip*dpi/96 + 0.5)
                    size = (actual.right-actual.left, actual.bottom-actual.top)
                    assert size == (pixels(196)-pixels(166), pixels(40)-pixels(12)), (dpi,size)
                    dpi_sizes[str(dpi)] = size
            finally:
                user.SendMessageW(hwnd, 0x02E0, original_dpi | original_dpi << 16, ctypes.byref(parent))
            measured["dpi_transition_native_pixels"] = dpi_sizes
            # Query focus in the application's UI thread without using foreground input.
            class ThreadInfo(ctypes.Structure):
                _fields_ = [("size", wintypes.DWORD), ("flags", wintypes.DWORD),
                            *((name, wintypes.HWND) for name in ("active","focus","capture","menu","move","caret")),
                            ("rect", wintypes.RECT)]
            def focused():
                info = ThreadInfo()
                info.size = ctypes.sizeof(info)
                return user.GetGUIThreadInfo(user.GetWindowThreadProcessId(hwnd, None), ctypes.byref(info)) and info.focus == child
            user.PostMessageW(hwnd, 0x100, 0x75, 1)
            wait(focused, "F6 focus")
            user.PostMessageW(child, 0x100, 13, 1)
            dialog = wait(lambda: next(iter(windows(proc.pid, "#32770")), None), "restart confirmation")
            assert caption(dialog) == "Restart to update"
            user.PostMessageW(dialog, 0x111, 2, 0)
            wait(lambda: not user.IsWindow(dialog), "cancel keeps window")
            center = wintypes.POINT()
            bounds = rect(child)
            center.x = (bounds.left + bounds.right) // 2
            center.y = (bounds.top + bounds.bottom) // 2
            assert user.ScreenToClient(hwnd, ctypes.byref(center))
            assert user.ChildWindowFromPointEx(hwnd, center, 1) == child
            user.SendMessageW(child, 0xf5, 0, 0)  # BM_CLICK exercises the native button.
            dialog = wait(lambda: next(iter(windows(proc.pid, "#32770")), None), "pointer restart")
            assert caption(dialog) == "Restart to update"
            user.PostMessageW(dialog, 0x111, 2, 0)
            wait(lambda: not user.IsWindow(dialog), "cancel pointer restart")
            user.PostMessageW(child, 0x7b, child, -1)
            menu(proc.pid, hwnd, "Hide for this release")
            wait(lambda: not user.IsWindowVisible(child), "hide release")
            wait(lambda: no_update_gap(hwnd),"dismissed update returns the cell to the caption")
        with open_browser("--open-full", "http://127.0.0.1:9/") as (_, hwnd):
            child = wait(lambda: button(hwnd), "persistent control")
            assert not user.IsWindowVisible(child)
        stage("v9.1.0")
        with sqlite3.connect(dbpath) as db:
            row = db.execute("SELECT state FROM session WHERE id=1").fetchone()
            state = json.loads(row[0])
            state["horizontal"] = True
            db.execute("UPDATE session SET state=? WHERE id=1", (json.dumps(state),))
        db.close()
        with open_browser() as (proc, hwnd):
            child = wait(lambda: button(hwnd) if user.IsWindowVisible(button(hwnd)) and "v9.1.0" in caption(button(hwnd)) else 0, "newer release")
            wait(lambda: navigation(hwnd,child,"horizontal",76,26), "horizontal navigation")

            def setting(key):
                with sqlite3.connect(dbpath) as db:
                    row = db.execute("SELECT value FROM desktop_settings WHERE key=?", (key,)).fetchone()
                db.close()
                return row[0] if row else None

            def activate_row(label):
                field = user.GetDlgItem(hwnd, 380)
                if not user.IsWindowVisible(field):
                    chord(hwnd, 0xBC, lambda: user.IsWindowVisible(field))
                user.SendMessageW(field, 0x0C, 0, label)
                user.PostMessageW(field, 0x100, 13, 1)
                wait(lambda: value(field) == "", "reveal " + label)
                user.PostMessageW(hwnd, 0x100, 13, 1)

            with sqlite3.connect(dbpath) as db:
                # Hold the scheduler lease so exercising the real switches stays offline.
                db.execute("UPDATE portable_update_status SET last_check=unixepoch() WHERE installation=?", (str(exe),))
            db.close()
            activate_row("Check for releases hourly")
            wait(lambda: setting("updates.schedule") == 1, "enable metadata checks")
            assert setting("updates.automatic") == 0
            activate_row("Automatic app updates")
            wait(lambda: setting("updates.automatic") == 1, "enable automatic installation")
            assert setting("updates.schedule") == 1
            activate_row("Automatic app updates")
            wait(lambda: setting("updates.automatic") == 0, "disable automatic installation")
            assert setting("updates.schedule") == 1
            activate_row("Check for an app update")
            dialog = wait(lambda: next(iter(windows(proc.pid, "#32770")), None), "restart from About")
            assert caption(dialog) == "Restart to update"
            user.PostMessageW(dialog, 0x111, 2, 0)
            wait(lambda: not user.IsWindow(dialog), "cancel About restart")

        with sqlite3.connect(dbpath) as db:
            db.execute("INSERT OR REPLACE INTO visual_preferences(key,value) VALUES('tabs.compact',1),('show.forward',0)")
        db.close()
        with open_browser("--open-full","http://127.0.0.1:9/") as (_, hwnd):
            child = wait(lambda: button(hwnd) if user.IsWindowVisible(button(hwnd)) else 0, "dense strip update")
            wait(lambda: navigation(hwnd,child,"dense_hidden_forward",76,26,count=2,top=4), "compact strip with Forward hidden")
        with sqlite3.connect(dbpath) as db:
            db.execute("INSERT OR REPLACE INTO desktop_settings(key,value) VALUES('external_compact',1)")
        db.close()
        with open_browser("--open","http://127.0.0.1:9/") as (_, hwnd):
            child = wait(lambda: button(hwnd) if user.IsWindowVisible(button(hwnd)) else 0,"external window update")
            wait(lambda: user.IsWindowVisible(user.GetDlgItem(hwnd,0x764)), "compact window header")
            wait(lambda: navigation(hwnd,child,"compact_window",76,26,count=2), "compact window navigation")

        with open_browser("--private") as (_, hwnd):
            child = wait(lambda: button(hwnd), "private control")
            assert not user.IsWindowVisible(child)
        return {"geometry": measured, **{name: True for name in (
            "hidden_without_release", "native_icon_and_versioned_name", "beside_reload_after_resize", "no_empty_cell_or_drag_block", "compact_window", "dense_strip_respects_hidden_actions",
            "keyboard_focus_and_restart", "pointer_restart", "cancel_preserves_session", "dismissal_survives_restart",
            "new_release_reappears", "horizontal_layout", "hidden_in_private_window",
            "independent_update_preferences_in_about", "restart_from_about",
        )}}


if __name__ == "__main__":
    print(json.dumps(run(Path(sys.argv[1]).resolve()), indent=2))
