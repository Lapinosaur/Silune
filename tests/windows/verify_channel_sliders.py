"""Exercise the six native component sliders on the colour picker's open draft."""
import ctypes
from ctypes import wintypes

import win32gui

from verify_address_line import value
from verify_link_preview import user
from verify_native_bubbles import snapshot
from verify_shortcut_badges import focused


def verify_channel_sliders(dlg):
    control = lambda identifier: user.GetDlgItem(dlg, identifier)
    send = user.SendMessageW
    original = value(control(513))
    dpi = user.GetDpiForWindow(dlg)
    px = lambda n: (n * dpi + 48) // 96
    text = lambda identifier, content: send(control(identifier), 0x0C, 0, content)
    try:
        for first in (601, 611):
            for index, maximum in enumerate((360, 100, 100)):
                text(513, "#3985A8")
                edit = control(first + index)
                frame = control(first + index + 30)
                assert user.IsWindowVisible(frame)
                assert win32gui.GetClassName(frame).lower() == "msctls_trackbar32"
                assert send(frame, 0x402, 0, 0) == maximum
                _, _, width, height = win32gui.GetClientRect(frame)
                y = height - px(5)
                point = lambda x: (y << 16) | (x & 0xFFFF)

                # Cross both endpoints in the same capture, including outside the control.
                send(frame, 0x201, 1, point(width // 2))
                assert focused(dlg, frame)
                for x, expected in ((-8, 0), (width + 8, maximum)):
                    send(frame, 0x200, 1, point(x))
                    assert float(value(edit)) == expected, (first, index, expected, value(edit))
                    assert send(frame, 0x400, 0, 0) == expected
                send(frame, 0x202, 0, point(width + 8))
                for key, expected in ((0x24, 0), (0x27, 1), (0x23, maximum), (0x25, maximum - 1)):
                    send(frame, 0x100, key, 0)
                    assert float(value(edit)) == expected, (first, index, key, value(edit))
                # Native range requests affect the backing value.
                send(frame, 0x405, 1, 34)
                assert float(value(edit)) == 34

                # Home/End retain their normal caret behaviour inside the editable text.
                send(dlg, 0x28, edit, 1)
                assert focused(dlg, edit)
                old = value(edit)
                send(edit, 0x100, 0x24, 0)
                assert int(send(edit, 0xB0, 0, 0)) & 0xFFFF == 0 and value(edit) == old
                send(edit, 0x100, 0x23, 0)
                assert int(send(edit, 0xB0, 0, 0)) & 0xFFFF == len(old) and value(edit) == old

            text(513, "#BCBCBC")
            assert value(control(first + 2)) == "73.7"
            for index in (0, 2):
                frame = control(first + 30 + index)
                image = snapshot(frame)
                left = px(5)
                right = image.width - px(5) - 1
                y = (image.height - px(6) + image.height - px(3)) // 2
                pixel = lambda fraction: image.getpixel((round(left + fraction * (right - left)), y))
                if index == 0:
                    # Force the thumb to an endpoint and sample the always-visible hue ramp.
                    send(frame, 0x100, 0x24, 0)
                    image = snapshot(frame)
                    yellow_green, purple = pixel(.25), pixel(.75)
                    assert yellow_green[1] > 220 and yellow_green[2] < 35, yellow_green
                    assert purple[1] < 35 and purple[2] > 220, purple
                else:
                    assert max(pixel(.05)) < 40 and min(pixel(.94)) > 220
                    center = round(left + .737 * (right - left))
                    assert min(image.getpixel((center,y))) > 235
                    assert max(image.getpixel((center - px(3),y))) < 130
        # The editor is a sibling window above the frame. Check real hit-testing
        # at the top, middle and bottom of the thumb on standard and high DPI.
        for layout_dpi in (96, 120, 144, 192):
            suggested = wintypes.RECT(*win32gui.GetWindowRect(dlg))
            send(dlg, 0x02E0, (layout_dpi << 16) | layout_dpi, ctypes.byref(suggested))
            scaled = lambda n: (n * layout_dpi + 48) // 96
            for identifier in (633,643):
                frame = control(identifier)
                left, top, right, bottom = win32gui.GetWindowRect(frame)
                start = left + scaled(5)
                end = right - scaled(5) - 1
                x = round(start + .737 * (end - start))
                y = bottom - (scaled(6) + scaled(3) + 1) // 2
                for row in (y-scaled(3), y, y+scaled(3)):
                    point = win32gui.ScreenToClient(dlg, (x,row))
                    hit = win32gui.ChildWindowFromPointEx(dlg, point, 1 | 2)
                    assert hit == frame, ("covered thumb", layout_dpi, identifier, win32gui.GetDlgCtrlID(hit), row-top)
    finally:
        suggested = wintypes.RECT(*win32gui.GetWindowRect(dlg))
        send(dlg, 0x02E0, (dpi << 16) | dpi, ctypes.byref(suggested))
        text(513, original)
        send(dlg, 0x28, control(513), 1)
