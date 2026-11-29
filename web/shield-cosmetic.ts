((enabled: boolean) => {
    const key = Symbol.for("aeris.shield.cosmetic");
    const registry = document as typeof document & {[key]?: CSSStyleSheet};
    const active = registry[key];
    if (!enabled) {
        if (active) {
            document.adoptedStyleSheets = document.adoptedStyleSheets.filter(sheet => sheet !== active);
            delete registry[key];
        }
        return;
    }
    if (active) return;

    const selectors = [
        ".adsbygoogle", "ins.adsbygoogle", '[id^="google_ads_"]', '[id^="div-gpt-ad"]',
        '[id^="taboola-"]', "#taboola-below-article", 'iframe[src*="doubleclick.net"]',
        'iframe[src*="googlesyndication"]', 'iframe[src*="amazon-adsystem"]',
        ".ad-slot", ".ad-slot-container", ".top-banner-ad-container", ".ad-leaderboard",
        ".ad-billboard", ".ad-giga", ".ad-mpu", ".ad-mrec", ".ad-unit", ".adunit",
        ".adslot", ".dfp-ad", ".gpt-ad", ".w_ad"
    ];
    const rules: [string[], string][] = [
        [["as.com", "elpais.com"], ".ad"],
        [["theguardian.com"], ".top-fronts-banner-ad-container"],
        [["independent.co.uk", "the-independent.com"], "#billboard-wrapper"],
        [["cnn.com"], ".ad-slot-header__wrapper"],
        [["albumoftheyear.org"], ".headerAd, .homePageAdSquare"],
        [["reddit.com"], "shreddit-ad-post, shreddit-comments-page-ad, shreddit-sidebar-ad, shreddit-dynamic-ad-link, comment-tree-ad, .promotedlink"]
    ];
    const host = location.hostname.toLowerCase().replace(/\.$/, "");
    for (const [domains, selector] of rules) {
        if (domains.some(domain => host === domain || host.endsWith("." + domain))) {
            selectors.push(selector);
        }
    }
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(selectors.join(",") + "{display:none!important}");
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    registry[key] = sheet;
})
