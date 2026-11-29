(() => {
    if (location.hostname.toLowerCase().replace(/\.$/, "") !== SILUNE_SITE_HOST) return;
    const key: unique symbol = Symbol.for("aeris.siteStyle");
    const page = document as Document & { [key]?: CSSStyleSheet };
    if (!page[key] && !SILUNE_SITE_CSS) return;
    const sheets = page.adoptedStyleSheets.filter(sheet => sheet !== page[key]);
    if (SILUNE_SITE_CSS) {
        const sheet = new CSSStyleSheet();
        sheet.replaceSync(SILUNE_SITE_CSS);
        sheets.push(sheet);
        page[key] = sheet;
    } else {
        delete page[key];
    }
    page.adoptedStyleSheets = sheets;
})();
