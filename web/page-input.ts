// Page input handlers are installed once per document. Reapplying updates their flags.
(() => {
    const key = Symbol.for('aeris.pageInput');
    const flags = { back: BACKSPACE, middle: MIDDLE, peek: ENABLE_PEEK, split: ALT_SPLIT };
    if (window[key]) {
        Object.assign(window[key], flags);
        return;
    }
    window[key] = flags;
    function openModifiedLink(event: MouseEvent) {
        if (
            !event.isTrusted ||
            event.defaultPrevented ||
            event.altKey ||
            event.metaKey ||
            !(event.button === 1 || (event.button === 0 && event.ctrlKey))
        )
            return;
        const link = event
            .composedPath()
            .find(
                (node): node is HTMLAnchorElement | HTMLAreaElement =>
                    (node instanceof HTMLAnchorElement || node instanceof HTMLAreaElement) && !!node.href,
            );
        if (!link || !['http:', 'https:'].includes(link.protocol) || link.hasAttribute('download')) return;
        event.preventDefault();
        window.open(link.href, event.shiftKey ? 'aeris-link-front' : 'aeris-link-behind');
    }
    addEventListener('click', openModifiedLink);
    addEventListener('auxclick', openModifiedLink);
    addEventListener(
        'click',
        (event) => {
            if (
                !event.isTrusted ||
                event.defaultPrevented ||
                event.button !== 0 ||
                event.ctrlKey ||
                event.metaKey
            )
                return;
            const name =
                flags.peek && event.shiftKey && !event.altKey
                    ? 'aeris-link-peek'
                    : flags.split && event.altKey && !event.shiftKey
                      ? 'aeris-link-split'
                      : '';
            if (!name) return;
            const link = event
                .composedPath()
                .find((node): node is HTMLAnchorElement => node instanceof HTMLAnchorElement && !!node.href);
            if (!link || !['http:', 'https:'].includes(link.protocol) || link.hasAttribute('download'))
                return;
            event.preventDefault();
            window.open(link.href, name);
        },
        true,
    );
    addEventListener('keydown', (event) => {
        if (
            !event.isTrusted ||
            !flags.back ||
            event.key !== 'Backspace' ||
            event.repeat ||
            event.defaultPrevented ||
            event.ctrlKey ||
            event.altKey ||
            event.metaKey ||
            document.designMode === 'on' ||
            event
                .composedPath()
                .some(
                    (node) =>
                        node instanceof HTMLElement &&
                        (node.isContentEditable || node.matches('input,textarea,select,[role=textbox],[role=combobox],[role=listbox],[role=menu]')),
                )
        )
            return;
        event.preventDefault();
        history.go(event.shiftKey ? 1 : -1);
    });
    addEventListener('mousedown', (event) => {
        if (
            event.button === 1 &&
            !flags.middle &&
            !event
                .composedPath()
                .some((node) => node instanceof Element && node.matches('a[href],area[href]'))
        )
            event.preventDefault();
    });
})();
