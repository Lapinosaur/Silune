"""Exercise the shared page dropdown in an actual Reader session."""

import hashlib
import json
from pathlib import Path
import sys

from verify_link_preview import wait
from verify_reader_styles import run as run_reader


def observe(look, result):
    page = look.page
    assert page.get_by_role("combobox", name="Reading appearance").count() == 1
    assert look.evaluate("el => getComputedStyle(el).appearance") == "base-select"
    result["themes"] = {}
    for theme in ("light", "dark"):
        look.select_option(theme)
        colors = look.evaluate("""el => {
            const control = getComputedStyle(el), popup = getComputedStyle(el, '::picker(select)');
            return {control: control.backgroundColor, ink: control.color, popup: popup.backgroundColor,
                    scheme: control.colorScheme, radius: popup.borderRadius};
        }""")
        assert colors["scheme"] == theme and colors["radius"] == "4px", colors
        assert (
            colors["control"] == colors["popup"] and colors["control"] != colors["ink"]
        ), colors
        result["themes"][theme] = colors
    assert result["themes"]["light"]["control"] != result["themes"]["dark"]["control"]
    isolation = look.evaluate("""el => {
        const external = document.createElement('select');
        document.body.append(external);
        const site = getComputedStyle(external).appearance;
        external.remove();
        const multiple = document.createElement('select');
        multiple.multiple = true;
        el.after(multiple);
        const listbox = getComputedStyle(multiple).appearance;
        multiple.remove();
        return {site, listbox};
    }""")
    assert isolation["site"] != "base-select" and isolation["listbox"] != "base-select"
    result["isolation"] = isolation
    look.select_option("light")
    look.evaluate("""el => {
        window.fixtureSelectEvents = [];
        for (const event of ['input','change'])
            el.addEventListener(event, e => window.fixtureSelectEvents.push([e.type,el.value,e.isTrusted]));
    }""")
    look.focus()
    page.keyboard.press("Space")
    wait(lambda: look.evaluate("el => el.matches(':open')"), "native picker open")
    page.keyboard.press("ArrowDown")
    page.keyboard.press("Enter")
    assert look.input_value() == "dark"
    assert page.evaluate("window.fixtureSelectEvents") == [
        ["input", "dark", True],
        ["change", "dark", True],
    ]
    result["keyboard_events"] = page.evaluate("window.fixtureSelectEvents")
    look.evaluate("""el => {
        for (let i=0;i<60;i++) el.add(new Option('Fixture option ' + i,'fixture-' + i));
    }""")
    look.focus()
    page.keyboard.press("Space")
    wait(lambda: look.evaluate("el => el.matches(':open')"), "long picker open")
    measure = """el => {
        const rect = el.options[2].getBoundingClientRect();
        const picker = getComputedStyle(el,'::picker(select)');
        return {x: rect.x + rect.width/2, y: rect.y + rect.height/2, initialRow: rect.top,
                popupSize: parseFloat(picker.blockSize), viewport: window.innerHeight,
                overflow: picker.overflowY, overscroll: picker.overscrollBehaviorY,
                pageScroll: document.scrollingElement.scrollTop,
                readerScroll: el.getRootNode().host.parentElement.scrollTop};
    }"""
    start = look.evaluate(measure)
    assert 0 < start["popupSize"] <= start["viewport"] * 0.55 + 1, start
    assert start["overflow"] == "auto" and start["overscroll"] == "contain", start
    page.mouse.move(start["x"], start["y"])
    page.mouse.wheel(0, 540)
    wait(
        lambda: look.evaluate(measure)["initialRow"] < start["initialRow"] - 50,
        "wheel scrolls picker",
    )
    end = look.evaluate(measure)
    assert (
        start["pageScroll"] == end["pageScroll"]
        and start["readerScroll"] == end["readerScroll"]
    )
    result["long_list"] = {
        "options": look.locator("option").count(),
        "before": start,
        "after": end,
    }
    page.keyboard.press("Escape")
    assert not look.evaluate("el=>el.matches(':open')") and look.input_value() == "dark"
    assert look.evaluate("el=>el.getRootNode().activeElement===el")
    assert len(page.evaluate("window.fixtureSelectEvents")) == 2
    look.click()
    wait(lambda: look.evaluate("el => el.matches(':open')"), "pointer opens picker")
    look.locator("option[value=light]").click()
    assert look.input_value() == "light" and not look.evaluate(
        "el => el.matches(':open')"
    )
    assert page.evaluate("window.fixtureSelectEvents.slice(-2)") == [
        ["input", "light", True],
        ["change", "light", True],
    ]
    result["pointer_commit"] = True
    look.click()
    page.locator("dialog h1").click(position={"x": 1, "y": 1})
    assert (
        not look.evaluate("el => el.matches(':open')") and look.input_value() == "light"
    )
    result["outside_click_dismisses"] = True
    look.evaluate("el => el.disabled = true")
    assert (
        look.is_disabled()
        and look.evaluate("el=>getComputedStyle(el).cursor") == "not-allowed"
    )
    look.evaluate("el => el.disabled = false")
    page.emulate_media(forced_colors="active")
    forced = look.evaluate(
        "el => ({active: matchMedia('(forced-colors: active)').matches, ink:getComputedStyle(el).color, surface:getComputedStyle(el).backgroundColor})"
    )
    assert forced["active"] and forced["ink"] != forced["surface"]
    result.update(
        forced_colors=forced, escape_restores_focus=True, disabled_cursor=True
    )
    page.emulate_media(forced_colors="none")


def run(executable):
    result = {}
    run_reader(str(executable), observe_reader=lambda look: observe(look, result))
    return {
        "executable_sha256": hashlib.sha256(executable.read_bytes()).hexdigest(),
        **result,
    }


if __name__ == "__main__":
    print(json.dumps(run(Path(sys.argv[1]).resolve())))
