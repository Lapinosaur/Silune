(() => {
    const key = Symbol.for('aeris.pinLinks');
    const registry = window as typeof window & {[key]?: {mode: number}};
    const mode = PIN_MODE;
    if (registry[key]) { registry[key].mode = mode; return; }
    if (!mode) return;
    const flags = registry[key] = {mode};
    addEventListener('click', event => {
        if (!flags.mode || !event.isTrusted || event.defaultPrevented || event.button !== 0 ||
            event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
        const link = event.composedPath().find(n => n instanceof HTMLAnchorElement && n.href);
        if (!(link instanceof HTMLAnchorElement) || link.hasAttribute('download') || !['http:', 'https:'].includes(link.protocol) ||
            link.target && !['_self','_blank'].includes(link.target)) return;
        const dest = new URL(link.href);
        if (dest.origin === location.origin && dest.pathname === location.pathname && dest.search === location.search) return;
        if (/(?:^|[/.])(?:oauth2?|authorize|signin|login)(?:[/.]|$)/i.test(dest.hostname + dest.pathname)) return;
        if (flags.mode === 1 && (dest.hostname === location.hostname ||
            dest.hostname.endsWith('.' + location.hostname) || location.hostname.endsWith('.' + dest.hostname))) return;
        event.preventDefault();
        window.open(dest.href, 'aeris-pinned-link');
    });
})();
