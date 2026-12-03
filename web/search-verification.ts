(() => {
    if (window !== top || location.protocol !== 'https:') return;
    const dedicatedPage = /^\/sorry(?:\/(?:index\/?)?)?$/.test(location.pathname);
    if (!dedicatedPage && location.pathname !== '/search') return;
    const host = location.hostname.replace(/^www\./, '');
    if (!['google.com', 'google.fr', 'google.co.uk', 'google.de', 'google.es', 'google.it',
        'google.ca', 'google.be', 'google.ch', 'google.com.au', 'google.co.jp'].includes(host)) return;

    const marker = 'data-silune-check';
    const excluded = 'script,style,noscript,textarea,input,button,iframe,template,.g-recaptcha,[contenteditable=true]';
    const candidates = /(?<![\w:.])(?:[\da-f]*:[\da-f:.]*:[\da-f:.]+|[\da-f]+:[\da-f:]*:|::|(?:\d{1,3}\.){3}\d{1,3})(?![\w])/gi;
    function addresses(value: string) {
        return Array.from(value.matchAll(candidates)).flatMap(match => {
            const ip = match[0].replace(/\.+$/, '');
            if (ip.includes(':')) {
                try { new URL('http://[' + ip + ']/'); } catch { return []; }
            } else if (!ip.split('.').every(part => Number(part) <= 255)) return [];
            return [{ start: match.index, value: ip }];
        });
    }

    const revealedAddresses = new Set<() => void>();
    function toggle(show: (revealed: boolean) => void, ip?: string) {
        const spoiler = SILUNE_SPOILER(ip, 'IP address', setShown);
        function setShown(revealed: boolean) {
            spoiler.render(revealed);
            show(revealed);
            if (revealed) revealedAddresses.add(hide);
            else revealedAddresses.delete(hide);
        }
        function hide() { setShown(false); }
        spoiler.host.className = 'silune-ip';
        show(false);
        return spoiler.host;
    }

    function mask(text: Text) {
        const parent = text.parentElement;
        if (!parent || parent.closest(excluded)) return;
        const source = text.data;
        const matches = addresses(source);
        if (!matches.length) return;
        const link = parent.closest('a');
        if (link) {
            if (!link.hasAttribute('data-silune-sensitive')) {
                link.setAttribute('data-silune-sensitive', '');
                link.before(toggle(visible => { link.hidden = !visible; }));
            }
            return;
        }
        const parts = document.createDocumentFragment();
        let last = 0;
        for (const match of matches) {
            parts.append(source.slice(last, match.start), toggle(() => {}, match.value));
            last = match.start + match.value.length;
        }
        parts.append(source.slice(last));
        text.replaceWith(parts);
    }
    function scan(root: Node) {
        if (root.nodeType === Node.TEXT_NODE) { mask(root as Text); return; }
        if (!(root instanceof Element) || root.closest(excluded)) return;
        const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        const nodes: Text[] = [];
        while (walker.nextNode()) nodes.push(walker.currentNode as Text);
        nodes.forEach(mask);
    }

    function challengeControl() {
        return document.querySelector<HTMLFormElement>('form#captcha-form')
            ?? document.querySelector('.g-recaptcha, iframe[src*="/recaptcha/"]');
    }
    function mount(control: Element) {
        const anchor = control.closest('form') ?? control;
        const card = anchor.parentElement;
        if (!card || card.hasAttribute(marker)) return;
        card.setAttribute(marker, '');
        const head = document.createElement('header');
        head.className = 'silune-check-head';
        const origin = document.createElement('span');
        origin.className = 'silune-check-origin';
        origin.textContent = location.hostname;
        const title = document.createElement('h1');
        title.textContent = 'Verify your search';
        head.append(origin, title);
        anchor.before(head);
        const sheet = new CSSStyleSheet();
        sheet.replaceSync(SILUNE_VERIFICATION_CSS);
        document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    }
    function protect() {
        window.addEventListener('pagehide', () => revealedAddresses.forEach(hide => hide()));
        const control = challengeControl();
        if (control) mount(control);
        if (document.body) scan(document.body);
        let styled = !!control;
        new MutationObserver(records => {
            if (!styled) {
                const next = challengeControl();
                if (next) { mount(next); styled = true; }
            }
            for (const record of records) {
                if (record.type === 'characterData') scan(record.target);
                else record.addedNodes.forEach(scan);
            }
        }).observe(document, { childList:true, subtree:true, characterData:true });
    }
    if (dedicatedPage) protect();
    else {
        // A rate-limited search can return the challenge at the search URL itself.
        const checkResponse = () => {
            const widget = challengeControl();
            const form = widget?.closest('form');
            if (!form || !document.body || document.getElementById('search')) return;
            const target = new URL(form.action, location.href);
            if (target.origin === location.origin && (form.id === 'captcha-form' || /^\/sorry(?:\/|$)/.test(target.pathname))) protect();
        };
        if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', checkResponse, { once:true });
        else checkResponse();
    }
})();
