"""Exercise native Settings with Windows UI Automation and keyboard input."""

import ctypes
from contextlib import closing
from pathlib import Path
import sys
import tempfile

from comtypes.client import CreateObject, GetModule
import win32con
import win32gui

from verify_browser_controls import chord
from verify_file_download_archive import seed
from verify_link_preview import user, wait
from verify_parked_tab_archive import debug_app, history_view


ui = GetModule("UIAutomationCore.dll")
ASK = "Ask where to save each file"
CARD = "As a card"
EDGE = "Edge to edge"
VK_OEM_COMMA = 0xbc


class Settings:
    def __init__(self, automation, hwnd):
        self.automation = automation
        self.root = automation.ElementFromHandle(hwnd)
        self.hwnd = hwnd
        self.search = wait(lambda: user.GetDlgItem(hwnd, 380), "Settings search field")
        chord(hwnd, VK_OEM_COMMA, lambda: user.IsWindowVisible(self.search))

    def control(self, name, role):
        auto = self.automation
        condition = auto.CreateAndCondition(
            auto.CreatePropertyCondition(ui.UIA_NamePropertyId, name),
            auto.CreatePropertyCondition(ui.UIA_ControlTypePropertyId, role),
        )
        try:
            return wait(lambda: self.root.FindFirst(ui.TreeScope_Descendants, condition),
                        f"Settings control {name!r} with UIA control type {role}")
        except AssertionError:
            self.describe_tree()
            raise

    def describe_tree(self):
        def describe(element):
            return (element.CurrentName, element.CurrentControlType, element.CurrentClassName,
                    element.CurrentNativeWindowHandle, element.CurrentProviderDescription)

        print("Settings window", hex(self.hwnd), describe(self.root), flush=True)
        nodes = self.root.FindAll(ui.TreeScope_Descendants, self.automation.CreateTrueCondition())
        for i in range(min(nodes.Length, 100)):
            print("UIA", describe(nodes.GetElement(i)), flush=True)

        def child(hwnd, _):
            if win32gui.GetParent(hwnd) == self.hwnd and win32gui.IsWindowVisible(hwnd):
                print("Child HWND", hex(hwnd), describe(self.automation.ElementFromHandle(hwnd)),
                      flush=True)
        win32gui.EnumChildWindows(self.hwnd, child, None)

    def button(self, name):
        element = self.control(name, ui.UIA_ButtonControlTypeId)
        assert element.CurrentIsEnabled and not element.CurrentIsOffscreen, name
        return element.GetCurrentPattern(ui.UIA_InvokePatternId).QueryInterface(
            ui.IUIAutomationInvokePattern)

    def radio(self, name):
        element = self.control(name, ui.UIA_RadioButtonControlTypeId)
        return element.GetCurrentPattern(ui.UIA_SelectionItemPatternId).QueryInterface(
            ui.IUIAutomationSelectionItemPattern)

    def expect_frame(self, name):
        other = EDGE if name == CARD else CARD
        wait(lambda: self.radio(name).CurrentIsSelected and not self.radio(other).CurrentIsSelected,
             f"only {name!r} is selected")

    def expect_focus(self, name):
        wait(lambda: self.control(name, ui.UIA_RadioButtonControlTypeId).CurrentHasKeyboardFocus,
             f"UIA reports keyboard focus on {name!r}")

    def checkbox(self):
        element = self.control(ASK, ui.UIA_CheckBoxControlTypeId)
        return element.GetCurrentPattern(ui.UIA_TogglePatternId).QueryInterface(
            ui.IUIAutomationTogglePattern)

    def press(self, key):
        # A provider may focus the painted shell or a native child window.
        thread = user.GetWindowThreadProcessId(self.hwnd, None)
        caller = ctypes.windll.kernel32.GetCurrentThreadId()
        assert user.AttachThreadInput(caller, thread, True)
        try:
            target = win32gui.GetFocus()
            assert target == self.hwnd or win32gui.IsChild(self.hwnd, target), "Settings focus"
            scan = user.MapVirtualKeyW(key, 0)
            data = 1 | (scan << 16)
            if key in (win32con.VK_LEFT, win32con.VK_RIGHT):
                data |= 1 << 24
            win32gui.PostMessage(target, win32con.WM_KEYDOWN, key, data)
            win32gui.PostMessage(target, win32con.WM_KEYUP, key, data | 0xc0000000)
        finally:
            user.AttachThreadInput(caller, thread, False)


def verify(exe):
    user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    automation = CreateObject(ui.CUIAutomation, interface=ui.IUIAutomation)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp, closing(
        seed(Path(tmp), [{"url": "aeris://history"}], side_width=200, settings_page="general")
    ) as db:
        db.executescript("""
            CREATE TABLE visual_preferences(key TEXT PRIMARY KEY, value INTEGER NOT NULL);
            INSERT INTO visual_preferences VALUES('layout.cards', 1);
        """)
        with debug_app(exe, tmp) as (_, hwnd, ctx):
            history_view(ctx)
            settings = Settings(automation, hwnd)
            settings.button("Downloads").Invoke()
            settings.button("Save to")
            before = settings.checkbox().CurrentToggleState
            assert before in (ui.ToggleState_On, ui.ToggleState_Off)
            after = ui.ToggleState_Off if before == ui.ToggleState_On else ui.ToggleState_On
            settings.checkbox().Toggle()
            wait(lambda: settings.checkbox().CurrentToggleState == after, "checkbox changes state")

            settings.button("Appearance").Invoke()
            settings.expect_frame(CARD)
            settings.radio(EDGE).Select()
            settings.expect_frame(EDGE)
            settings.control(EDGE, ui.UIA_RadioButtonControlTypeId).SetFocus()
            settings.expect_focus(EDGE)
            settings.press(win32con.VK_LEFT)
            settings.expect_frame(CARD)
            settings.expect_focus(CARD)
            settings.press(win32con.VK_RIGHT)
            settings.expect_frame(EDGE)
            wait(lambda: db.execute("SELECT value FROM visual_preferences WHERE key='layout.cards'")
                 .fetchone() == (0,), "edge-to-edge preference written")

            settings.press(win32con.VK_ESCAPE)
            wait(lambda: not user.IsWindowVisible(settings.search), "Escape dismisses Settings")

        with debug_app(exe, tmp) as (_, hwnd, ctx):
            history_view(ctx)
            settings = Settings(automation, hwnd)
            settings.button("Downloads").Invoke()
            assert settings.checkbox().CurrentToggleState == after, "checkbox after restart"
            settings.button("Appearance").Invoke()
            settings.expect_frame(EDGE)
    print("Passed Settings navigation, actions, checkbox and radio patterns, keyboard, and restart.")


if __name__ == "__main__":
    verify(str(Path(sys.argv[1]).resolve()))
