(() => {
    // SipHash-2-4 over two 64-bit words. The WebView host verifies and consumes the
    // result synchronously so an explicit site's window.open keeps its WindowProxy.
    const k0 = BigInt("SILUNE_INTENT_FIRST"), k1 = BigInt("SILUNE_INTENT_SECOND");
    const random = crypto.getRandomValues.bind(crypto), now = Date.now.bind(Date);
    const mask = (1n << 64n) - 1n;
    const rot = (v: bigint, n: bigint) => ((v << n) | (v >> (64n - n))) & mask;
    const modes = ['link','dialog','aeris-link-front','aeris-link-behind','aeris-link-peek','aeris-link-split','aeris-pinned-link','aeris-pinned-peek','sidebar','bookmark'];
    function ticket(mode:string) {
        const index = modes.indexOf(mode), time = Math.floor(now()/1000);
        const noise = random(new BigUint64Array(1))[0];
        let a = k0 ^ 0x736f6d6570736575n, b = k1 ^ 0x646f72616e646f6dn;
        let c = k0 ^ 0x6c7967656e657261n, d = k1 ^ 0x7465646279746573n;
        function round() {
            a=(a+b)&mask; b=rot(b,13n)^a; a=rot(a,32n);
            c=(c+d)&mask; d=rot(d,16n)^c;
            a=(a+d)&mask; d=rot(d,21n)^a;
            c=(c+b)&mask; b=rot(b,17n)^c; c=rot(c,32n);
        }
        for (const word of [noise,(BigInt(time)<<8n)|BigInt(index),16n<<56n]) {
            d ^= word; round(); round(); a ^= word;
        }
        c ^= 255n; round(); round(); round(); round();
        return 'silune-action.'+index+'.'+time+'.'+noise.toString(16)+'.'+(a^b^c^d).toString(16);
    }
    const open = window.open.bind(window);
    const isControlB = (event: KeyboardEvent) => event.isTrusted && event.ctrlKey &&
        !event.altKey && !event.metaKey && !event.isComposing && event.key.toLowerCase() === 'b';
    addEventListener('keydown', event => {
        if (!isControlB(event) || !event.shiftKey || event.defaultPrevented) return;
        event.preventDefault();
        if (!event.repeat) open('about:blank', ticket('bookmark'));
    }, true);
    addEventListener('keydown', event => {
        if (!isControlB(event) || event.shiftKey || event.defaultPrevented) return;
        if (document.designMode === 'on' || event.composedPath().some(node =>
            node instanceof HTMLElement && (node.isContentEditable || node.matches('input,textarea,[role=textbox]'))
        )) return;
        event.preventDefault();
        if (!event.repeat) open('about:blank', ticket('sidebar'));
    });
    const realUrl = URL;
    const events = new Set(['aeris-link-front','aeris-link-behind','aeris-link-peek','aeris-link-split','aeris-pinned-link','aeris-pinned-peek']);
    let href = '', dialog = false, login = false;
    function capture(e: MouseEvent) {
        href = ''; dialog = false; login = false;
        if (!e.isTrusted) return;
        const path = e.composedPath();
        const link = path.find((el): el is HTMLAnchorElement | HTMLAreaElement =>
            el instanceof HTMLAnchorElement || el instanceof HTMLAreaElement);
        if (link && !link.hasAttribute('download') && ['https:','http:'].includes(link.protocol)) href = link.href;
        const button = path.find((el): el is HTMLElement => el instanceof HTMLElement && el.matches('button,input[type=submit],input[type=button],[role=button]'));
        if (button) {
            dialog = button.getAttribute('aria-haspopup') === 'dialog';
            const label = button.getAttribute('aria-label') || (button as HTMLInputElement).value || button.innerText;
            login = /\b(sign[ -]?in|log[ -]?in|continue with|connect (?:with|to))\b/i.test(label || '');
        }
        setTimeout(() => { href = ''; dialog = false; login = false; }, 0);
    }
    addEventListener('click', capture, true);
    addEventListener('auxclick', capture, true);

    window.open = function(url, name, features) {
        let dest: URL;
        try { dest = new realUrl(String(url || 'about:blank'), document.baseURI); }
        catch { return open(url, name, features); }
        const action = String(name || '');
        if (href && dest.href === href && (events.has(action) || !action.startsWith('aeris-'))) {
            href = '';
            return open(url, ticket(events.has(action) ? action : 'link'), features);
        }
        if ((dialog && dest.origin === location.origin) ||
            (login && dest.protocol === 'https:' && /\/(?:oauth2?|authorize|signin|login)(?:\/|$)/i.test(dest.pathname))) {
            dialog = false; login = false;
            return open(url,ticket('dialog'),features);
        }
        return open(url,name,features);
    };

    function modified(event: MouseEvent) {
        if (window === window.top || !href || !event.isTrusted || event.defaultPrevented || event.altKey ||
            event.metaKey || !(event.button === 1 || (event.button === 0 && event.ctrlKey))) return;
        event.preventDefault();
        const chosen=href; href='';
        open(chosen,ticket(event.shiftKey ? 'aeris-link-front' : 'aeris-link-behind'));
    }
    addEventListener('click', modified);
    addEventListener('auxclick', modified);

    // Dispatch the declared destination through the native tab handler. Site handlers that
    // cancel the link keep control. The pinned-tab policy gets first refusal on blank targets.
    addEventListener('click', (event: MouseEvent) => {
        if (!href || !event.isTrusted || event.defaultPrevented || event.button !== 0 ||
            event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
        const link = event.composedPath().find((el): el is HTMLAnchorElement | HTMLAreaElement =>
            el instanceof HTMLAnchorElement || el instanceof HTMLAreaElement);
        if (!link || link.href !== href) return;
        const name = link.target || document.querySelector('base[target]')?.getAttribute('target') || '';
        if (!name || ['_self','_parent','_top','_unfencedtop'].includes(name.toLowerCase())) return;
        if (name.toLowerCase() !== '_blank' && Array.from(document.querySelectorAll('iframe[name],frame[name]')).some(f=>f.getAttribute('name')===name)) return;
        window[Symbol.for('silune.pinnedClick')]?.(event);
        if (event.defaultPrevented) return;
        event.preventDefault();
        const chosen = href;
        href = '';
        open(chosen, ticket('link'));
    });
})();
