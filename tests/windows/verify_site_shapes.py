from pathlib import Path
from playwright.sync_api import sync_playwright
import json,os
root=Path(__file__).resolve().parents[2]
src=root/'target'/'web'
with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=str(Path(os.environ["ProgramFiles(x86)"])/"Microsoft/Edge/Application/msedge.exe"),headless=True)
    page=browser.new_page()
    page.set_content('<input id="field"><div contenteditable id="edit"></div><button id="surface">Page</button><div id="card" style="width:120px;height:80px">Target</div>')
    undo=(src/'shape-undo.js').read_text('utf8').replace('AVAILABLE','true')
    picker=(src/'pick-element.js').read_text('utf8').replace('ALLOW_SHAPES','true').replace('CAN_UNDO','true')
    picker=picker.replace('BROWSER_SELECTION_STYLE',json.dumps((root/'src/design_system/element-selection.css').read_text('utf8')))
    picker=picker.replace('BROWSER_HINT_STYLE',json.dumps((root/'src/design_system/page-hint.css').read_text('utf8')))
    styles = root / 'src/design_system'
    widget = (src/'keycaps.js').read_text('utf8').strip().rstrip(';')
    tooltip = (src/'tooltip.js').read_text('utf8').strip().rstrip(';')
    picker = picker.replace('BROWSER_KEYCAP_WIDGET', widget.replace('BROWSER_TOOLTIP_WIDGET', tooltip))
    picker = picker.replace('BROWSER_KEYCAP_STYLE', json.dumps((styles/'keycaps.css').read_text('utf8') + (styles/'tooltip.css').read_text('utf8')))
    def arm(script):
        page.evaluate('script => { window.undoResult = undefined; Promise.resolve(eval(script)).then(v => window.undoResult=v); }',script)
    for script in (undo,picker):
        arm(script)
        for field in ('#field','#edit'):
            page.locator(field).focus()
            page.keyboard.type('typed')
            page.keyboard.press('Control+z')
            assert page.evaluate("window.undoResult === undefined")
            assert page.locator(field).evaluate("el => (el.value ?? el.textContent) === ''"),field
        page.locator('#surface').focus()
        page.keyboard.press('Control+z')
        assert page.evaluate("window.undoResult?.undo === true")
    arm(picker)
    r=page.locator('#card').bounding_box()
    page.mouse.move(r['x']+20,r['y']+20);page.mouse.down();page.mouse.move(r['x']+48,r['y']+30);page.mouse.up()
    assert page.evaluate('window.undoResult.shape')==[28,10,0,0]
    arm(picker)
    page.mouse.move(r['x']+r['width']-1,r['y']+r['height']-1);page.mouse.down();page.mouse.move(r['x']+r['width']+9,r['y']+r['height']+4);page.mouse.up()
    assert page.evaluate('window.undoResult.shape')==[0,0,130,85]
    browser.close()
(root.parent/'site-shape-verification.json').write_text(json.dumps(dict(trusted_move=True,trusted_resize=True,inline_undo=True,picker_undo=True,input_native_undo=True,contenteditable_native_undo=True),indent=2))
