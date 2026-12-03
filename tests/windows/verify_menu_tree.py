"""Inspect actual native popup windows and open their children through the keyboard."""

import ctypes
from ctypes import wintypes
from verify_link_preview import user, wait, windows


def submenu(pid, parent, label):
    handle = user.SendMessageW(parent, 0x1E1, 0, 0)
    for i in range(user.GetMenuItemCount(handle)):
        text = ctypes.create_unicode_buffer(256)
        user.GetMenuStringW(handle, i, text, len(text), 0x400)
        if text.value != label:
            continue
        child = user.GetSubMenu(handle, i)
        assert child, (label, "must be a submenu")
        user.SendMessageW(parent, 0x1E5, i, 0)
        user.PostMessageW(parent, 0x100, 0x27, 1)
        return wait(
            lambda: next(
                (
                    h
                    for h in windows(pid, "#32768")
                    if user.SendMessageW(h, 0x1E1, 0, 0) == child
                ),
                None,
            ),
            label,
        )
    raise AssertionError(label)


def rounded(hwnd):
    gdi = ctypes.windll.gdi32
    region = gdi.CreateRectRgn(0, 0, 0, 0)
    try:
        if user.GetWindowRgn(hwnd, region) > 1:
            # Windows versions without compositor corner preferences use a real region.
            bounds = wintypes.RECT()
            assert gdi.GetRgnBox(region, ctypes.byref(bounds)) > 1
            assert not gdi.PtInRegion(region, 0, 0)
            assert not gdi.PtInRegion(region, bounds.right - 1, bounds.bottom - 1)
            assert gdi.PtInRegion(region, bounds.right // 2, 1)
            assert gdi.PtInRegion(region, 1, bounds.bottom // 2)
        else:
            preference = ctypes.c_int()
            assert ctypes.windll.dwmapi.DwmGetWindowAttribute(hwnd, 33, ctypes.byref(preference), 4) == 0
            assert preference.value == 2, "menu must opt into composited round corners"
        from verify_native_bubbles import snapshot

        image = snapshot(hwnd, client_only=False)
        middle = image.width // 2
        rim = [image.getpixel((middle, y)) for y in range(3)]
        contrast = (wintypes.DWORD * 4)()
        contrast[0] = ctypes.sizeof(contrast)
        assert user.SystemParametersInfoW(0x42, contrast[0], ctypes.byref(contrast), 0)
        if not contrast[1] & 1:
            assert rim in [
                [(73, 73, 73), (39, 39, 39), (39, 39, 39)],
                [(226, 226, 226), (250, 250, 250), (250, 250, 250)],
            ], rim
            menu = user.SendMessageW(hwnd, 0x1E1, 0, 0)
            outer = wintypes.RECT()
            assert user.GetWindowRect(hwnd, ctypes.byref(outer))
            scale = user.GetDpiForWindow(hwnd) / 96
            for i in range(user.GetMenuItemCount(menu)):
                if (
                    not user.GetSubMenu(menu, i)
                    or user.GetMenuState(menu, i, 0x400) & 3
                ):
                    continue
                item = wintypes.RECT()
                assert user.GetMenuItemRect(0, menu, i, ctypes.byref(item))
                x = item.right - outer.left - round(10 * scale)
                y = (item.top + item.bottom) // 2 - outer.top
                ink = image.crop(
                    (
                        x - round(4 * scale),
                        y - round(5 * scale),
                        x + round(4 * scale) + 1,
                        y + round(5 * scale) + 1,
                    )
                )
                assert (
                    sum(1 for pixel in ink.getdata() if abs(pixel[0] - rim[1][0]) > 110)
                    >= 4
                ), "submenu arrow must contrast with its surface"
    finally:
        gdi.DeleteObject(region)

def presented(hwnd, dark):
    """Sample the composed popup. PrintWindow redraws it and masks first-frame regressions."""
    import win32gui
    from PIL import ImageGrab

    outer = win32gui.GetWindowRect(hwnd)
    menu = user.SendMessageW(hwnd, 0x1E1, 0, 0)
    background = (39, 39, 39) if dark else (250, 250, 250)
    destructive = (255, 166, 166) if dark else (148, 43, 44)
    danger_hover = (83, 52, 53) if dark else (255, 227, 223)
    image = ImageGrab.grab(outer, all_screens=True)
    # The PrintWindow path cannot observe the compositor's curved outline. Sample
    # inside its upper-left arc, where the border blends into the solid popup.
    pref = ctypes.c_int()
    if ctypes.windll.dwmapi.DwmGetWindowAttribute(hwnd, 33, ctypes.byref(pref), 4) == 0 and pref.value == 2:
        scale = user.GetDpiForWindow(hwnd) / 96
        radius = round(8 * scale)
        rim = (73, 73, 73) if dark else (226, 226, 226)
        lo, hi = sorted((background[0], rim[0]))
        arc = [image.getpixel((x,y)) for x in range(radius) for y in range(radius)
               if 0 < (radius-x-.5)**2 + (radius-y-.5)**2 < radius**2]
        assert len({r for r,g,b in arc if r==g==b and lo+1 < r < hi-1}) >= 2, "missing antialiasing at menu rim"
    for i in range(user.GetMenuItemCount(menu)):
        label = ctypes.create_unicode_buffer(256)
        user.GetMenuStringW(menu, i, label, len(label), 0x400)
        if not label.value:
            continue
        rect = wintypes.RECT()
        assert user.GetMenuItemRect(0, menu, i, ctypes.byref(rect))
        x, y = rect.left - outer[0], rect.top - outer[1]
        w, h = rect.right - rect.left, rect.bottom - rect.top
        assert win32gui.WindowFromPoint((rect.left + w//2, rect.top + h//2)) == hwnd
        row = image.crop((x+8, y+2, x+w-12, y+h-2))
        colors = {rgb:n for n,rgb in row.getcolors(row.width*row.height)}
        state = user.GetMenuState(menu, i, 0x400)
        if not state & 0x80:
            assert colors.get(background, 0) > row.width*row.height/2, label.value
        elif not state & 3:
            # The hover is owner-drawn inside the HWND. Its AA must be independent
            # of whether the desktop supports composited outer corners.
            scale = user.GetDpiForWindow(hwnd) / 96
            left, top = x + round(5 * scale), y + round(scale)
            radius = round(7 * scale)
            hover = image.getpixel((left + radius + 2, top + 2))
            patch = image.crop((left, top, left + radius, top + radius))
            assert len(set(patch.getdata()) - {background, hover}) >= 2, "jagged hover for " + label.value
        ink = row.crop((0,0,min(row.width,130),row.height))
        assert any(80 < max(abs(c[i]-background[i]) for i in range(3))
                   for n,c in ink.getcolors(ink.width*ink.height) if n>=2), label.value
        if label.value == "Close tab" and not state & 3:
            assert colors.get(destructive, 0) >= 2, "Close tab needs destructive ink"
            if state & 0x80:
                assert colors.get(danger_hover, 0) > row.width*row.height/2, "destructive hover"
