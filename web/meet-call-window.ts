// Opt-in for this top-level Meet document only. The host also verifies the opener and user gesture.
(() => {
    if (location.origin !== 'https://meet.google.com' || self !== top) return;
    const api = window.documentPictureInPicture;
    if (!api) return;
    const key = Symbol.for('Search.MeetDocumentWindow');
    const previous = api[key];
    if (!ENABLED) {
        previous?.dispose();
        return;
    }
    if (previous) return;
    const request = Object.getOwnPropertyDescriptor(api, 'requestWindow');
    const getter = Object.getOwnPropertyDescriptor(api, 'window');
    let child = null;
    let activation = false,
        expiry = 0;
    const inputs = ['click', 'pointerup', 'keydown'];
    const remember = (event: Event) => {
        if (!event.isTrusted) return;
        activation = true;
        clearTimeout(expiry);
        expiry = setTimeout(() => {
            activation = false;
        }, 0);
    };
    for (const type of inputs) window.addEventListener(type, remember, true);
    const close = () => {
        if (child && !child.closed) child.close();
        child = null;
    };
    const restore = (name: string, descriptor: PropertyDescriptor | undefined) => {
        if (descriptor) Object.defineProperty(api, name, descriptor);
        else delete api[name];
    };
    const dispose = () => {
        close();
        clearTimeout(expiry);
        for (const type of inputs) window.removeEventListener(type, remember, true);
        window.removeEventListener('pagehide', dispose);
        restore('requestWindow', request);
        restore('window', getter);
        delete api[key];
    };
    const nativeWindow = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(api), 'window')?.get;
    const requestWindow = async (options: { width?: number; height?: number } = {}) => {
        if (!activation || !navigator.userActivation.isActive)
            throw new DOMException('Open the floating controls from a user gesture.', 'NotAllowedError');
        activation = false;
        if (child && !child.closed) {
            child.focus();
            return child;
        }
        const width = Math.round(Math.max(160, Math.min(900, Number(options.width) || 420)));
        const height = Math.round(Math.max(100, Math.min(720, Number(options.height) || 280)));
        const popup = window.open(
            'about:blank',
            'aeris-meet-call-controls',
            `width=${width},height=${height}`,
        );
        if (!popup) throw new DOMException('The floating call window was blocked.', 'NotAllowedError');
        child = popup;
        popup.addEventListener(
            'pagehide',
            () => {
                if (child === popup) child = null;
            },
            { once: true },
        );
        let event;
        try {
            event = new DocumentPictureInPictureEvent('enter', { window: popup });
        } catch {
            event = new Event('enter');
            Object.defineProperty(event, 'window', { value: popup });
        }
        api.dispatchEvent(event);
        return popup;
    };
    try {
        Object.defineProperty(api, 'requestWindow', {
            configurable: true,
            writable: true,
            value: requestWindow,
        });
        Object.defineProperty(api, 'window', {
            configurable: true,
            get: () => (child && !child.closed ? child : (nativeWindow?.call(api) ?? null)),
        });
        Object.defineProperty(api, key, { configurable: true, value: { dispose } });
        window.addEventListener('pagehide', dispose, { once: true });
    } catch {
        dispose();
    }
})();
