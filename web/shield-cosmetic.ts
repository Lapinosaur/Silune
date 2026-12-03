declare const SILUNE_KAA_CSS: string;

((enabled: boolean) => {
    const key = Symbol.for("aeris.shield.cosmetic");
    const registry = document as typeof document & {[key]?: {sheet: CSSStyleSheet; events: AbortController}};
    const active = registry[key];
    if (!enabled) {
        if (active) {
            active.events.abort();
            document.adoptedStyleSheets = document.adoptedStyleSheets.filter(sheet => sheet !== active.sheet);
            delete registry[key];
        }
        return;
    }
    if (active) return;

    const interstitial = ':is(.ad-interstitial,#ad-interstitial,.interstitial-ad,.ad-overlay,#ad-overlay,.ad-modal,#ad-modal,.ad-takeover,[data-ad-format="interstitial"],[data-ad-format="vignette"],ins.adsbygoogle[data-vignette-loaded],:is(dialog,[role="dialog"],[popover])[aria-label="advertisement" i]):not(html,body)';
    const adDialog = ':is(dialog,[role="dialog"],[popover]):has(> iframe[title="advertisement" i]:only-child, > ins.adsbygoogle:only-child)';
    const selectors = [
        interstitial, adDialog, ".ad-modal-backdrop", ".ad-interstitial-backdrop", ".ad-overlay-backdrop",
        ".adsbygoogle", "ins.adsbygoogle", '[id^="google_ads_"]', '[id^="div-gpt-ad"]',
        '[id^="taboola-"]', "#taboola-below-article", 'iframe[src*="doubleclick.net"]',
        'iframe[src*="googlesyndication"]', 'iframe[src*="amazon-adsystem"]',
        ".ad-slot", ".ad-slot-container", ".top-banner-ad-container", ".ad-leaderboard",
        ".ad-banner", ".sidebar-ad", '[data-ad-slot]:not(html,body)', 'iframe[title="advertisement" i]',
        ".ad-billboard", ".ad-giga", ".ad-mpu", ".ad-mrec", ".ad-unit", ".adunit",
        ".adslot", ".dfp-ad", ".gpt-ad", ".w_ad"
    ];
    const rules: [string[], string][] = [
        [["as.com", "elpais.com"], ".ad"],
        [["theguardian.com"], ".top-fronts-banner-ad-container"],
        [["independent.co.uk", "the-independent.com"], "#billboard-wrapper"],
        [["cnn.com"], ".ad-slot-header__wrapper"],
        [["albumoftheyear.org"], ".headerAd, .homePageAdSquare"],
        [["reddit.com"], "shreddit-ad-post, shreddit-comments-page-ad, shreddit-sidebar-ad, shreddit-dynamic-ad-link, comment-tree-ad, .promotedlink"],
        [["youtube.com", "youtube-nocookie.com"],
            "ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-promoted-sparkles-web-renderer, " +
            "ytd-display-ad-renderer, ytd-action-companion-ad-renderer, ytd-companion-slot-renderer, " +
            "ytm-promoted-sparkles-web-renderer, ytm-companion-slot, .ytp-ad-overlay-container, " +
            "ytd-rich-item-renderer:has(> #content > ytd-ad-slot-renderer)"]
    ];
    const host = location.hostname.toLowerCase().replace(/\.$/, "");
    for (const [domains, selector] of rules) {
        if (domains.some(domain => host === domain || host.endsWith("." + domain))) {
            selectors.push(selector);
        }
    }
    const sheet = new CSSStyleSheet();
    const openAd = interstitial + ':not([hidden],[aria-hidden="true"],dialog:not([open]),[popover]:not(:popover-open))';
    const otherModal = ':is(dialog:modal,[role="dialog"][aria-modal="true"]:not([hidden],[aria-hidden="true"]))' + ':not(' + interstitial + ')';
    const lock = ':is(.modal-open,.no-scroll,.noscroll,.ad-modal-open,.ad-interstitial-open,[style*="overflow" i])';
    const withAd = ':root:has(' + openAd + '):not(:has(' + otherModal + ',:fullscreen))';
    sheet.replaceSync(selectors.join(",") + "{display:none!important}" +
        withAd + lock + "," + withAd + " body" + lock + "{overflow-y:auto!important}" +
        (host === "kaa.lt" || host.endsWith(".kaa.lt") ? SILUNE_KAA_CSS : ""));
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    // A hidden modal still makes the whole document inert. Release that native
    // state for identified ads, including dialogs opened before DOMContentLoaded.
    const modalAd = interstitial + "," + adDialog;
    for (const dialog of document.querySelectorAll<HTMLDialogElement>("dialog:modal")) {
        if (dialog.matches(modalAd)) dialog.close();
    }
    const events = new AbortController();
    document.addEventListener("beforetoggle", (event: ToggleEvent) => {
        if (event.newState === "open" && event.target instanceof Element && event.target.matches(modalAd)) {
            event.preventDefault();
        }
    }, {capture:true, signal:events.signal});
    registry[key] = {sheet, events};
})
