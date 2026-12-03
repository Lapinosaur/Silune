"""Exercise both sidebar edges, the compact layout and restoration across restarts."""
import ctypes
import json
from pathlib import Path
import sqlite3
import sys
import tempfile

import win32gui
from verify_browser_controls import application, user
from verify_link_preview import wait


def verify_grip_cursor(window, x, y, scale, right):
    # Position the test window beneath a stationary pointer. Only its own UI
    # thread receives the mouse messages, including during capture.
    origin = win32gui.GetWindowRect(window)
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    owner = user.GetWindowThreadProcessId(window, None)
    assert user.AttachThreadInput(caller, owner, True)
    cursor = user.LoadCursorW(None, 32644)  # IDC_SIZEWE
    assert cursor
    def hover(px, py=y):
        pointer = win32gui.GetCursorPos()
        target = win32gui.ClientToScreen(window, (px, py))
        left, top, _, _ = win32gui.GetWindowRect(window)
        win32gui.SetWindowPos(window, 0, left + pointer[0] - target[0], top + pointer[1] - target[1],
                              0, 0, 0x15)  # Keep size, z-order and activation.
        user.SendMessageW(window, 0x20, window, (0x200 << 16) | 1)
        return user.GetCursor()
    inward = 1 if right else -1
    outer = x + inward * round(80 * scale)
    try:
        edge_x = x - inward * round(9 * scale)
        wait(lambda: hover(edge_x, y - round(55 * scale)) == cursor, "resize arrow along the plain edge")
        system_cursors = {0, cursor, user.LoadCursorW(None, 32512), user.LoadCursorW(None, 32649)}
        def hand_at(px):
            shown = hover(px)
            return shown if shown not in system_cursors else None
        open_hand = wait(lambda: hand_at(x), "open hand over grip")
        user.SendMessageW(window, 0x201, 1, (y << 16) | x)
        try:
            closed_hand = wait(lambda: (c if (c := hand_at(x)) != open_hand else None), "closed hand on press")
        finally:
            user.SendMessageW(window, 0x202, 0, (y << 16) | x)
        wait(lambda: hover(x) == open_hand, "open hand again after releasing the grip")
        user.SendMessageW(window, 0x201, 1, (y << 16) | x)
        try:
            assert hover(outer) == closed_hand, "closed hand should follow capture outside the grip"
        finally:
            user.SendMessageW(window, 0x202, 0, (y << 16) | outer)
        wait(lambda: hover(x + inward * round(34 * scale)) != closed_hand, "closed hand clears after release")
    finally:
        win32gui.SetWindowPos(window, 0, origin[0], origin[1], 0, 0, 0x15)
        user.AttachThreadInput(caller, owner, False)


def verify(exe, right):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        profile = Path(temp) / "AerisPrototype"
        profile.mkdir()
        with sqlite3.connect(profile / "library.sqlite") as db:
            db.executescript("CREATE TABLE desktop_settings(key TEXT PRIMARY KEY,value INTEGER NOT NULL); INSERT INTO desktop_settings VALUES('welcome_complete',1); CREATE TABLE session(id INTEGER PRIMARY KEY,state TEXT NOT NULL); CREATE TABLE visual_preferences(key TEXT PRIMARY KEY,value INTEGER NOT NULL);")
            db.execute("INSERT INTO visual_preferences VALUES('tabs.layout',?)", [int(right)])
            db.execute("INSERT INTO session VALUES(1,?)", [json.dumps({"side_width":210,"tabs":[{"url":"aeris://history"}]})])
        db.close()
        for restored in (False, True):
            with application(str(exe),temp) as (_,window):
                host = wait(lambda: win32gui.FindWindowEx(window,0,"AerisPageHost",None),"page host")
                width,height = win32gui.GetClientRect(window)[2:]
                scale = user.GetDpiForWindow(window)/96
                def edge():
                    left,_,r,_ = win32gui.GetWindowRect(host)
                    x = win32gui.ScreenToClient(window, (r if right else left,0))[0]
                    return (width-x if right else x)/scale
                def near(target):
                    return abs(edge()-target)<2
                def point(distance, y):
                    x = round(distance*scale)
                    return (int(y)<<16) | (width-x if right else x)
                def drag(start, finish):
                    y = height//2
                    user.SendMessageW(window,0x201,1,point(start,y))
                    user.SendMessageW(window,0x200,1,point(finish,y))
                    user.SendMessageW(window,0x202,0,point(finish,y))
                wait(lambda:near(52 if restored else 210),"restored sidebar width")
                if not restored:
                    if "--cursor" in sys.argv[2:]:
                        verify_grip_cursor(window, point(198, 0), height // 2, scale, right)
                        print("Verified edge arrow, open hand and held hand on the " + ("right" if right else "left") + " grip.", flush=True)
                        return
                    drag(198, 138)
                    wait(lambda:near(138),"narrow label column")
                    y = height // 2
                    user.SendMessageW(window, 0x201, 1, point(136, y))
                    for pointer, expected in [(124, 132), (121, 132), (137, 137), (121, 132), (116, 52)]:
                        user.SendMessageW(window, 0x200, 1, point(pointer, y))
                        wait(lambda: near(expected), f"drag at {pointer} reaches width {expected}")
                    user.SendMessageW(window, 0x202, 0, point(116, y))
                    wait(lambda:near(52),"icon rail")
                    field = wait(lambda: user.GetDlgItem(window,380),"settings field")
                    settings = point(26,height-round(24*scale))
                    for expected in (True,False):
                        for message in (0x201,0x202):
                            user.SendMessageW(window,message,int(message==0x201),settings)
                        wait(lambda: bool(user.IsWindowVisible(field)) == expected, "compact settings button")
                else:
                    drag(50,140)
                    assert near(52)
                    drag(50,176)
                    wait(lambda:near(176),"expanded column")
    print("Verified " + ("right" if right else "left") + " sidebar resize, snap, hysteresis and restore.")


if __name__ == "__main__":
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    for right in (False,True):
        verify(Path(sys.argv[1]).resolve(),right)
