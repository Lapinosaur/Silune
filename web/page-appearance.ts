(() => {
    const root = document.documentElement;
    if (!(root instanceof HTMLHtmlElement) || !document.body) return;
    const previous = document.getElementById('aeris-appearance-sheet');
    if (previous?.tagName === 'STYLE') {
        previous.dispatchEvent(new Event('aeris-dispose'));
        previous.remove();
    }
    if (!DARKEN && !FADE) return;
    const style = document.createElement('style');
    style.id = 'aeris-appearance-sheet';
    const rules = [];
    if (DARKEN && window !== window.top) {
        const elements = [document.body, root];
        const rgb = elements
            .map((el) => getComputedStyle(el).backgroundColor.match(/[\d.]+/g))
            .find((c) => c && (c.length === 3 || Number(c[3]) > 0.1));
        const hasDarkScheme = getComputedStyle(root).colorScheme.split(/\s+/).includes('dark');
        if (
            (rgb &&
                rgb.slice(0, 3).reduce((v, n, i) => v + Number(n) * [0.2126, 0.7152, 0.0722][i], 0) > 165) ||
            (!rgb && !hasDarkScheme)
        ) {
            rules.push(
                'html { background: white; filter: invert(.92) hue-rotate(180deg) !important; } img, video, canvas, svg image, iframe { filter: invert(1) hue-rotate(180deg); }',
            );
        }
    }
    if (FADE) {
        const thumb = '(prefers-color-scheme: dark)';
        const active = matchMedia(thumb).matches ? '#ffffff78' : '#00000070';
        rules.push(
            ':where(html,body,*) { scrollbar-width: thin; scrollbar-color: transparent transparent; } html[data-aeris-scrolling],html[data-aeris-scrolling] * { scrollbar-color: ' +
                active +
                ' transparent; }',
        );
        let timer;
        const scroll = () => {
            root.setAttribute('data-aeris-scrolling', '');
            clearTimeout(timer);
            timer = setTimeout(() => root.removeAttribute('data-aeris-scrolling'), 700);
        };
        document.addEventListener('scroll', scroll, { capture: true, passive: true });
        style.addEventListener(
            'aeris-dispose',
            () => {
                clearTimeout(timer);
                document.removeEventListener('scroll', scroll, true);
                root.removeAttribute('data-aeris-scrolling');
            },
            { once: true },
        );
    }
    style.textContent = rules.join('\n');
    (document.head || root).append(style);
})();
