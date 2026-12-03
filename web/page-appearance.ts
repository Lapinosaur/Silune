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
                '@media (forced-colors: none) { html { background: white; filter: invert(.92) hue-rotate(180deg) !important; } img, video, canvas, svg image, iframe { filter: invert(1) hue-rotate(180deg); } }',
            );
        }
    }
    if (FADE) {
        const marker = 'data-aeris-scrolling';
        const transparent = 'transparent transparent';
        rules.push(`
            @media (forced-colors: none) {
                :where(*) { scrollbar-width: thin; scrollbar-color: transparent transparent; }
                [${marker}] { scrollbar-color: #00000070 transparent; }
                @media (prefers-color-scheme: dark) {
                    [${marker}] { scrollbar-color: #ffffff78 transparent; }
                }
            }
        `);
        const active = new Map<Element, { timeout: number; animation?: Animation }>();
        const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)');
        const forcedColors = matchMedia('(forced-colors: active)');
        const scroll = (event: Event) => {
            const target = event.target === document ? root : event.target;
            if (!(target instanceof Element) || forcedColors.matches) return;
            const prior = active.get(target);
            if (prior) {
                clearTimeout(prior.timeout);
                prior.animation?.cancel();
            } else {
                target.setAttribute(marker, '');
            }
            const state = { timeout: 0, animation: undefined as Animation | undefined };
            const finish = () => {
                if (active.get(target) !== state) return;
                target.removeAttribute(marker);
                active.delete(target);
            };
            state.timeout = window.setTimeout(() => {
                if (reduceMotion.matches || forcedColors.matches || !target.isConnected) {
                    finish();
                    return;
                }
                const color = getComputedStyle(target).scrollbarColor;
                state.animation = target.animate([{ scrollbarColor: color }, { scrollbarColor: transparent }], 160);
                state.animation.onfinish = finish;
            }, 700);
            active.set(target, state);
        };
        document.addEventListener('scroll', scroll, { capture: true, passive: true });
        style.addEventListener(
            'aeris-dispose',
            () => {
                document.removeEventListener('scroll', scroll, true);
                for (const [target, state] of active) {
                    clearTimeout(state.timeout);
                    state.animation?.cancel();
                    target.removeAttribute(marker);
                }
                active.clear();
            },
            { once: true },
        );
    }
    style.textContent = rules.join('\n');
    (document.head || root).append(style);
})();
