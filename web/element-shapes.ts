(() => {
    if (location.hostname.toLowerCase().replace(/\.$/, "") !== SILUNE_SITE_HOST) return;
    const key: unique symbol = Symbol.for("aeris.elementShapes");
    const page = document as Document & { [key]?: CSSStyleSheet };
    if (!page[key] && !SILUNE_ELEMENT_SHAPES.length) return;
    const sheet = new CSSStyleSheet();
    for (const [selector, [x, y, width, height]] of SILUNE_ELEMENT_SHAPES) {
        try {
            const rule = sheet.cssRules[sheet.insertRule(selector + " {}")];
            if (!(rule instanceof CSSStyleRule)) continue;
            if (x || y) rule.style.setProperty("translate", `${x}px ${y}px`, "important");
            if (width > 0) rule.style.setProperty("width", width + "px", "important");
            if (height > 0) rule.style.setProperty("height", height + "px", "important");
        } catch {
            // Skip invalid saved selectors independently.
        }
    }
    page.adoptedStyleSheets = page.adoptedStyleSheets.filter(item => item !== page[key]).concat(sheet);
    page[key] = sheet;
})();
