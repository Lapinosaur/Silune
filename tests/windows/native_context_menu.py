"""Invoke an item in WebView2's native context menu on the current test desktop."""

import os
import subprocess
import win32gui


def invoke_context_item(label):
    handles = []

    def collect(handle, _):
        if win32gui.IsWindowVisible(handle) and win32gui.GetClassName(handle) == "Chrome_WidgetWin_1":
            handles.append(handle)
        return True

    win32gui.EnumWindows(collect, None)
    for handle in handles:
        script = f"""
Add-Type -AssemblyName UIAutomationClient
$menu = [Windows.Automation.AutomationElement]::FromHandle([intptr]{handle})
$name = [Windows.Automation.PropertyCondition]::new(
    [Windows.Automation.AutomationElement]::NameProperty, $env:SILUNE_TEST_MENU_ITEM)
$item = $menu.FindFirst([Windows.Automation.TreeScope]::Descendants, $name)
if ($item) {{
    $item.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Write-Output "invoked"
}}
"""
        result = subprocess.run(["powershell", "-NoProfile", "-Command", script],
                                capture_output=True, text=True, timeout=10,
                                env=dict(os.environ, SILUNE_TEST_MENU_ITEM=label))
        if result.stdout.strip() == "invoked":
            return True
    return False
