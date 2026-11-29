(() => {
    const key = Symbol.for('aeris.shapeUndo');
    const registry = document as typeof document & {[key]?: () => void};
    if (registry[key]) {
        if (!AVAILABLE) registry[key]();
        return null;
    }
    if (!AVAILABLE) return null;
    return new Promise(resolve => {
        const handlers = new AbortController();
        const finish = (value: {href: string; undo: boolean} | null) => {
            handlers.abort();
            delete registry[key];
            resolve(value);
        };
        registry[key] = () => finish(null);
        document.addEventListener('keydown', event => {
            if (!event.isTrusted || event.defaultPrevented || event.isComposing || !event.ctrlKey ||
                event.shiftKey || event.altKey || event.metaKey || event.key.toLowerCase() !== 'z') return;
            if (Reflect.has(document, Symbol.for('aeris.elementPicker')) || document.designMode === 'on') return;
            if (event.composedPath().some(el => el instanceof Element &&
                ((el instanceof HTMLElement && el.isContentEditable) || el.matches('input,textarea,select,[role=textbox]') || el.localName.includes('-')))) return;
            event.preventDefault();
            event.stopImmediatePropagation();
            finish({href: location.href, undo: true});
        }, {capture: true, signal: handlers.signal});
        window.addEventListener('pagehide', () => finish(null), {once: true, signal: handlers.signal});
    });
})()
