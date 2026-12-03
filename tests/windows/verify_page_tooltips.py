"""Check delegated page and Reader hints against a disposable Windows WebView2 profile."""

import hashlib
import json
from pathlib import Path
import sys

from verify_reader_styles import run as reader_run


def verify(exe):
    install = (Path(__file__).resolve().parents[2] / "target/web/tooltip.js").read_text(encoding="utf-8").strip().rstrip(";")
    checks = {}

    def inspect(look):
        page = look.page
        hints = page.get_by_role("tooltip")
        close = page.get_by_role("button", name="Exit reading mode")
        look.evaluate("el => el.setAttribute('aria-describedby', 'existing-description')")
        look.hover()
        page.get_by_role("tooltip", name="Reading appearance").wait_for(timeout=3000)
        assert look.get_attribute("aria-describedby").split() == ["existing-description", "silune-tooltip"]
        assert look.evaluate("el => el.getRootNode().getElementById('silune-tooltip').matches(':popover-open')")
        checks["reader_hover_opens_one_scoped_top_layer_description"] = True
        page.keyboard.press("Escape")
        hints.wait_for(state="hidden")
        assert look.is_visible(), "Dismissing a hint must keep the Reader dialog open"
        assert look.get_attribute("aria-describedby") == "existing-description"
        checks["escape_restores_existing_description"] = True
        look.focus()
        page.keyboard.press("Tab")
        page.get_by_role("tooltip", name="Exit reading mode").wait_for()
        assert close.evaluate("el => el.matches(':focus-visible')")
        checks["keyboard_focus_displays_reader_action"] = True

        def colors():
            return hints.evaluate("el => [getComputedStyle(el).color, getComputedStyle(el).backgroundColor]")
        def read_color(scheme):
            look.select_option(scheme)
            close.hover()
            page.get_by_role("tooltip", name="Exit reading mode").wait_for()
            return colors()
        light = read_color("light")
        dark = read_color("dark")
        assert dark != light and dark[0] != dark[1] and light[0] != light[1], (dark,light)
        checks["light_and_dark_reader_surfaces_have_distinct_tooltip_colors"] = {"light":light, "dark":dark}
        page.emulate_media(forced_colors="active")
        assert hints.evaluate("el => getComputedStyle(el).boxShadow") == "none"
        page.emulate_media(forced_colors="none")
        checks["forced_colors_removes_tooltip_shadow"] = True

        same = look.evaluate("(el, source) => { const initialize=eval(source); const root=el.getRootNode(); const original=root.__siluneTooltip; const a=initialize(root); const b=initialize(document); return original===a && b===initialize(document) && a!==b; }", install)
        assert same
        look.hover()
        page.get_by_role("tooltip",name="Reading appearance").wait_for()
        assert page.evaluate("!document.querySelector('.silune-tooltip:popover-open')")
        checks["initializing_twice_reuses_controller_and_document_ignores_shadow_triggers"] = True
        close.evaluate("""el => { const root=el.getRootNode(); const panel=document.createElement('div');
            Object.assign(panel.style,{position:'fixed',bottom:'0',right:'0',width:'180px',height:'140px',overflow:'auto',background:'Canvas'});
            const button=document.createElement('button'); button.textContent='Inspect'; button.dataset.tip='An explanation that wraps near the viewport edge';
            button.id='tooltip-edge'; button.style.margin='108px 0 0 115px'; panel.append(button);
            const spacer=document.createElement('div');spacer.style.height='600px';panel.append(spacer);root.append(panel); }""")
        edge = page.locator("#tooltip-edge")
        edge.hover()
        page.get_by_role("tooltip", name="An explanation that wraps near the viewport edge").wait_for()
        def bounds():
            return edge.evaluate("""el => {const a=el.getBoundingClientRect(), t=el.getRootNode().querySelector('.silune-tooltip').getBoundingClientRect(); return [a.top,t.bottom,t.left,innerWidth-t.right]}""")
        y, bottom, left, right = bounds()
        assert bottom <= y and min(left,right)>=7
        checks["bottom_right_tooltip_flips_above_and_clamps_to_viewport"] = True
        # Pin for this geometry assertion so moving the anchor under the pointer does not dismiss hover.
        edge.evaluate("el=>el.getRootNode().__siluneTooltip.toggle(el)")
        edge.evaluate("el=>el.parentElement.scrollBy({top:24,behavior:'instant'})")
        page.wait_for_function("""before=>{const root=document.querySelector('dialog > div').shadowRoot;
            const a=root.getElementById('tooltip-edge').getBoundingClientRect(), t=root.querySelector('.silune-tooltip').getBoundingClientRect();
            return a.top<before-20 && (Math.abs(a.top-t.bottom-8)<2 || Math.abs(t.top-a.bottom-8)<2);
        }""",arg=y,timeout=3000)
        edge.evaluate("el=>el.remove()")
        hints.wait_for(state="hidden")
        checks["nested_scroll_tracks_anchor_and_removal_dismisses"] = True
        assert look.evaluate("""(el,source)=>{const init=eval(source);const holder=document.createElement('div'); const root=holder.attachShadow({mode:'open'});
            const abort=new AbortController();const a=init(root,abort.signal);abort.abort();return !root.__siluneTooltip && init(root)!==a;}""",install)
        checks["aborting_owner_releases_root_for_reinstallation"] = True

    reader_run(exe, observe_reader=inspect)
    return checks


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    report={"executable_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),"checks":verify(str(binary))}
    formatted=json.dumps(report,indent=2)
    if len(sys.argv)>2:
        Path(sys.argv[2]).write_text(formatted+"\n",encoding="utf-8")
    print(formatted)
