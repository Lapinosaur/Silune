(() => {
    type Link = HTMLAnchorElement | HTMLAreaElement;
    type PinPolicy = {mode: number; keep: boolean; site: string | null};
    type LinkNavigation = Event & {
        destination: {url: string};
        sourceElement?: Element;
        userInitiated: boolean;
    };
    const key = Symbol.for('aeris.pinLinks');
    const registry = window as typeof window & {[key]?: PinPolicy; navigation?: EventTarget};
    const policy = {mode: PIN_MODE, keep: PIN_KEEPS_SITE, site: PIN_SITE};
    if (registry[key]) {
        Object.assign(registry[key], policy);
        return;
    }
    if (!policy.mode) return;
    registry[key] = policy;
    const signIn = new Set([
        'login', 'log-in', 'log_in', 'logon', 'signin', 'sign-in', 'sign_in', 'signon',
        'logout', 'log-out', 'signout', 'sign-out', 'auth', 'oauth', 'oauth2', 'sso', 'saml', 'authorize',
    ]);
    function isSignIn(url: URL): boolean {
        const first = url.hostname.split('.')[0];
        return signIn.has(first) || ['accounts', 'account', 'id', 'idp'].includes(first)
            || url.pathname.toLowerCase().split('/').some(part => signIn.has(part.split('.')[0]));
    }
    function route(event: Event, url: URL) {
        if (!policy.mode || !event.cancelable || event.defaultPrevented || !['http:', 'https:'].includes(url.protocol)) return;
        const current = new URL(location.href);
        const host = url.hostname.replace(/\.$/, '');
        const sameSite = host === current.hostname.replace(/\.$/, '')
            || (policy.site && (host === policy.site || host.endsWith('.' + policy.site)));
        const destination = new URL(url);
        current.hash = '';
        destination.hash = '';
        let target: string;
        if (policy.mode === 2 && destination.href !== current.href && !isSignIn(url)) {
            target = 'aeris-pinned-link';
        } else if (policy.keep && !sameSite) {
            target = 'aeris-pinned-peek';
        } else {
            return;
        }
        event.preventDefault();
        window.open(url.href, target);
    }
    function isLink(node: EventTarget): node is Link {
        return node instanceof HTMLAnchorElement || node instanceof HTMLAreaElement;
    }
    // A navigate event describes the browser's default link activation. Pages
    // that take over a click and call pushState or submit a form keep it.
    registry.navigation?.addEventListener('navigate', (event: LinkNavigation) => {
        if (event.userInitiated && isLink(event.sourceElement) && !event.sourceElement.hasAttribute('download')) {
            route(event, new URL(event.destination.url));
        }
    });
    const clicked = (event: MouseEvent) => {
        if (!policy.mode || !event.isTrusted || event.button !== 0 || event.ctrlKey
            || event.altKey || event.metaKey || event.shiftKey || event.defaultPrevented) return;
        const link = event.composedPath().find(isLink);
        if (!link?.href || link.hasAttribute('download')) return;
        const target = (link.target || document.querySelector('base[target]')?.getAttribute('target') || '_self').toLowerCase();
        if (target === '_blank' || (!registry.navigation && ['_self', '_top', '_parent'].includes(target))) {
            route(event, new URL(link.href));
        }
    };
    Object.defineProperty(window, Symbol.for('silune.pinnedClick'), { value: clicked });
    addEventListener('click', clicked);
})();
