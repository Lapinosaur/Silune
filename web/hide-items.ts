(() => {
    if (window !== window.top || !["http:", "https:"].includes(location.protocol)) return;
    const key: unique symbol = Symbol.for("silune.hiddenItems");
    const page = document as Document & { [key]?: () => void };
    page[key]?.();
    delete page[key];
    if (!SILUNE_HIDDEN_SELECTORS.length) return;

    const sheet = new CSSStyleSheet();
    const families = new Map<string, Map<string, Set<Element>>>();
    const hide = (selector: string) => sheet.insertRule(":is(" + selector
        + "):is(*,#silune-hidden):is(*,#silune-hidden):is(*,#silune-hidden){display:none!important}");
    for (const rule of SILUNE_HIDDEN_SELECTORS) {
        try {
            if (typeof rule === "string") {
                document.querySelector(rule);
                hide(rule);
            } else {
                document.querySelector(rule.family);
                if (!families.has(rule.family)) families.set(rule.family, new Map());
                families.get(rule.family).set(rule.identity, new Set());
            }
        } catch { /* Ignore a malformed rule without affecting its neighbors. */ }
    }

    const marked = new Set<Element>();
    const marker = "data-silune-hidden-" + crypto.getRandomValues(new Uint32Array(1))[0].toString(36);
    let observer: MutationObserver | undefined;
    if (families.size) {
        hide("[" + marker + "]");
        const familySelector = [...families.keys()].join(",");
        const identify = SILUNE_ELEMENT_IDENTITY;
        const reconcile = (changed: Set<Element>) => {
            const wanted = new Set<Element>();
            const identities = new Map<Element, string>();
            for (const [family, rules] of families) {
                for (const elements of rules.values()) {
                    for (const el of elements) if (!el.isConnected || changed.has(el)) elements.delete(el);
                }
                for (const el of changed) {
                    if (!el.isConnected || !el.matches(family)) continue;
                    if (!identities.has(el)) identities.set(el, identify(el));
                    rules.get(identities.get(el))?.add(el);
                }
                // A duplicate label is ambiguous. Reveal both rather than hiding a replacement.
                for (const elements of rules.values()) if (elements.size === 1) wanted.add(elements.values().next().value);
            }
            for (const el of marked) if (!wanted.has(el)) { el.removeAttribute(marker); marked.delete(el); }
            // Virtualized lists sometimes clone a previously hidden row, including its attributes.
            for (const el of changed) if (el.hasAttribute(marker) && !wanted.has(el)) el.removeAttribute(marker);
            for (const el of wanted) if (!marked.has(el)) { el.setAttribute(marker, ""); marked.add(el); }
        };
        observer = new MutationObserver(records => {
            const changed = new Set<Element>();
            for (const record of records) {
                for (let el = record.target instanceof Element ? record.target : record.target.parentElement; el; el = el.parentElement) {
                    if (marked.has(el) || el.matches(familySelector)) changed.add(el);
                }
                if (record.type === "attributes" && record.target instanceof Element) changed.add(record.target);
                for (const node of record.addedNodes) if (node instanceof Element) {
                    if (node.matches(familySelector)) changed.add(node);
                    for (const el of node.querySelectorAll(familySelector)) changed.add(el);
                }
            }
            reconcile(changed);
        });
        observer.observe(document, { subtree: true, childList: true, characterData: true, attributes: true,
            attributeFilter: ["class", "role", "aria-label"] });
        reconcile(new Set(document.querySelectorAll(familySelector)));
    }
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    page[key] = () => {
        observer?.disconnect();
        for (const el of marked) el.removeAttribute(marker);
        document.adoptedStyleSheets = document.adoptedStyleSheets.filter(item => item !== sheet);
    };
})();
