(() => {
    if (location.hostname.toLowerCase().replace(/\.$/, "") !== SILUNE_SITE_HOST) return;
    const key: unique symbol = Symbol.for("aeris.hiddenItems");
    const page = document as Document & { [key]?: CSSStyleSheet };
    if (!page[key] && !SILUNE_HIDDEN_SELECTORS.length) return;
    const sheet = new CSSStyleSheet();
    for (const selector of SILUNE_HIDDEN_SELECTORS) {
        try {
            document.querySelector(selector);
            sheet.insertRule(selector + " {display:none!important}");
        } catch {
            // A stale selector must not discard the remaining saved rules.
        }
    }
    page.adoptedStyleSheets = page.adoptedStyleSheets.filter(item => item !== page[key]).concat(sheet);
    page[key] = sheet;
})();
