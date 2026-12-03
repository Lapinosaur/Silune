"""Inspect intrinsic sizing and the decoded-frame backdrop in a real WebView2 PiP window."""
import ctypes
from ctypes import wintypes

import win32con
import win32gui

from verify_link_preview import wait


def verify_geometry(hwnd, frame, video):
    native = ctypes.windll.user32
    screen_rect = win32gui.GetWindowRect(hwnd)
    width = screen_rect[2] - screen_rect[0]
    height = screen_rect[3] - screen_rect[1]
    ratio = video.evaluate("v => v.videoWidth / v.videoHeight")
    assert abs(width / ratio - height) <= 1
    assert win32gui.GetClientRect(hwnd) == (0, 0, width, height)
    ambient = frame.locator("canvas[data-silune-pip-ambient]")
    wait(lambda: ambient.count() == 0, "backdrop released at the intrinsic ratio")
    # Native WMSZ_RIGHT snaps just inside the tolerance and leaves the opposite edge anchored.
    proposal = wintypes.RECT(0, 0, width + 4, height)
    native.SendMessageW(hwnd, 0x214, 2, ctypes.byref(proposal))
    assert proposal.left == 0 and abs(proposal.right - height * ratio) <= 1

    flags = win32con.SWP_NOMOVE | win32con.SWP_NOZORDER | win32con.SWP_NOACTIVATE
    try:
        win32gui.SetWindowPos(hwnd, None, 0, 0, width, height + 88, flags)
        wait(lambda: ambient.count() == 1, "ambient frame during freeform sizing")
        wait(lambda: ambient.evaluate("""c => {
            const pixels=c.getContext('2d').getImageData(0,0,1,1).data;
            return Math.max(...pixels.slice(0,3)) > 70 && getComputedStyle(c).filter.includes('blur');
        }"""), "backdrop sampled the playing video")
        previous = video.evaluate("v => v.currentTime")
        color = "c => [...c.getContext('2d').getImageData(0,0,1,1).data].slice(0,3)"
        first = ambient.evaluate(color)
        # Each ten-second scene is a different colour, and a paused seek still updates the background.
        video.evaluate("v => {v.currentTime = v.currentTime < 10 ? 12 : 2}")
        wait(lambda: sum(abs(a-b) for a,b in zip(first, ambient.evaluate(color))) > 100,
             "backdrop reflects the newly decoded frame")
        video.evaluate("(v, time) => {v.currentTime = time}", previous)
        assert video.evaluate("""v => {
            const b=v.getBoundingClientRect();
            return b.top > 10 && Math.abs(b.top - (innerHeight-b.bottom)) < 1.5 &&
                Math.abs(b.width / b.height - v.videoWidth/v.videoHeight) < .02;
        }""")
    finally:
        win32gui.SetWindowPos(hwnd, None, 0, 0, width, height, flags)
    wait(lambda: ambient.count() == 0, "ambient canvas detached after returning to ratio")
