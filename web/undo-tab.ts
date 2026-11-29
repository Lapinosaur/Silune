(() => {
    const slot = Symbol.for('aeris.lastTabUndo');
    window[slot]?.abort();
    const ctl = new AbortController();
    window[slot] = ctl;
    const opts: AddEventListenerOptions = { signal: ctl.signal };
    addEventListener('pointerdown', () => ctl.abort(), opts);
    addEventListener('input', () => ctl.abort(), opts);
    addEventListener(
        'keydown',
        (e) => {
            if (!e.isTrusted || ['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
            const normal = e.ctrlKey && !e.shiftKey && !e.altKey && !e.metaKey && e.key.toLowerCase() === 'z';
            const editable =
                document.designMode === 'on' ||
                document.querySelector('canvas, [role="application"]') ||
                e
                    .composedPath()
                    .some(
                        (n) =>
                            n instanceof HTMLElement &&
                            (n.isContentEditable || n.matches('input,textarea,select,[role="textbox"]')),
                    );
            ctl.abort();
            if (normal && !editable && !e.defaultPrevented) {
                e.preventDefault();
                window.open('about:blank', 'UNDO_NAME');
            }
        },
        opts,
    );
})();
