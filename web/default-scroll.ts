(() => {
    if (!(document.documentElement instanceof HTMLHtmlElement)) return;
    const sheet = new CSSStyleSheet();
    sheet.replaceSync('@layer aerisDefaults { @media (prefers-reduced-motion: no-preference) { :where(html) {scroll-behavior:smooth} } }');
    document.adoptedStyleSheets = [sheet, ...document.adoptedStyleSheets];
})();
