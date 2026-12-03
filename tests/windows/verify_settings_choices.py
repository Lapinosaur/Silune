"""Exercise the native Window cards, persisted choices, and keyboard radio navigation."""
import ctypes
from contextlib import closing
from pathlib import Path
import sys
import tempfile
import time
import win32gui
import win32ui
import win32con
from PIL import Image
from comtypes.client import CreateObject
from verify_file_download_archive import seed
from verify_link_preview import user, wait
from verify_parked_tab_archive import debug_app, history_view
from verify_settings_accessibility import CARD, EDGE, Settings, ui

def capture(window, output):
    left, top, right, bottom=win32gui.GetWindowRect(window)
    width,height=right-left,bottom-top
    dc=win32gui.GetWindowDC(window)
    original=win32ui.CreateDCFromHandle(dc)
    target=original.CreateCompatibleDC()
    bitmap=win32ui.CreateBitmap()
    bitmap.CreateCompatibleBitmap(original,width,height)
    previous=target.SelectObject(bitmap)
    try:
        assert user.PrintWindow(window,target.GetSafeHdc(),2)
        image=Image.frombuffer("RGB",(width,height),bitmap.GetBitmapBits(True),"raw","BGRX",0,1)
        assert len(image.resize((150,100)).getcolors(15000))>20
        image.save(output)
    finally:
        target.SelectObject(previous)
        win32gui.DeleteObject(bitmap.GetHandle())
        target.DeleteDC()
        win32gui.ReleaseDC(window,dc)

def click_control(window, element):
    bounds = element.CurrentBoundingRectangle
    assert bounds.right > bounds.left and bounds.bottom > bounds.top, element.CurrentName
    center = ((bounds.left + bounds.right) // 2, (bounds.top + bounds.bottom) // 2)
    x, y = win32gui.ScreenToClient(window, center)
    point = (y << 16) | (x & 0xffff)
    win32gui.SendMessage(window, win32con.WM_LBUTTONDOWN, win32con.MK_LBUTTON, point)
    win32gui.SendMessage(window, win32con.WM_LBUTTONUP, 0, point)


def verify(exe, output):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    with (tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp,
          closing(seed(Path(temp), [{"url": "aeris://history"}], side_width=200,
                       dark=True, settings_page="general")) as db,
          debug_app(str(exe), temp) as (_, window, ctx)):
        history_view(ctx)
        automation = CreateObject(ui.CUIAutomation, interface=ui.IUIAutomation)
        settings = Settings(automation, window)
        click_control(window, settings.control("Appearance", ui.UIA_ButtonControlTypeId))

        def stored(key):
            row = db.execute("SELECT value FROM visual_preferences WHERE key=?", (key,)).fetchone()
            return row[0] if row else None

        click_control(window, settings.control(EDGE, ui.UIA_RadioButtonControlTypeId))
        wait(lambda: stored("layout.cards") == 0, "edge-to-edge selected")
        click_control(window, settings.control(CARD, ui.UIA_RadioButtonControlTypeId))
        wait(lambda: stored("layout.cards") == 1, "card selected")
        if output:
            time.sleep(.25)
            capture(window, output)
        click_control(window, settings.control("Right", ui.UIA_RadioButtonControlTypeId))
        wait(lambda: stored("tabs.layout") == 1, "right side selected")
        settings.press(win32con.VK_RIGHT)
        wait(lambda: stored("tabs.layout") == 2, "arrow selects icons")
    print("Appearance previews passed pointer, persisted state and keyboard checks.")

if __name__=="__main__":
    verify(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve() if len(sys.argv)>2 else None)
