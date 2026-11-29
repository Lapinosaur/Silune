type TwinPath = [string, number[]];
type TwinAnchor = [string, number];
interface TwinPosition {
    x: number;
    y: number;
    detail?: { anchor?: TwinAnchor; nodes?: { path: TwinPath; x: number; y: number; anchor?: TwinAnchor }[] };
}
((url: string, saved: TwinPosition | null) => {
    if (location.href !== url) return;
    const slot = Symbol.for('aeris.twinReading');
    window[slot]?.dispose();
    const scope = new AbortController();
    const tracked = new Set<HTMLElement>();
    const root = document.scrollingElement || document.documentElement;
    const bounded = (n: number) => Math.max(-20000000, Math.min(20000000, Math.round(n)));
    const element = (n: unknown): n is HTMLElement =>
        n instanceof HTMLElement && n !== document.body && n !== document.documentElement;
    const safeId = (n: HTMLElement) =>
        /^[A-Za-z_][A-Za-z0-9_-]{0,95}$/.test(n.id) && document.getElementById(n.id) === n;
    function locator(n: HTMLElement): TwinPath | null {
        if (!element(n)) return null;
        const indexes = [];
        while (n && n !== document.documentElement && indexes.length < 16) {
            if (safeId(n)) return [n.id, indexes];
            const parent = n.parentElement;
            if (!parent) return null;
            let index = 0;
            for (let sibling = n.previousElementSibling; sibling; sibling = sibling.previousElementSibling) {
                if (++index > 1024) return null;
            }
            indexes.unshift(index);
            n = parent;
        }
        return n === document.documentElement ? ['', indexes] : null;
    }
    function locate(path: TwinPath | null) {
        if (!path) return null;
        let node: Element = path[0] ? document.getElementById(path[0]) : document.documentElement;
        for (const index of path[1]) node = node?.children[index];
        return element(node) ? node : null;
    }
    function remember(node: unknown) {
        if (!element(node) || node.matches('textarea,input,select') || node.isContentEditable) return;
        if (Math.abs(node.scrollTop) < 1 && Math.abs(node.scrollLeft) < 1 && !tracked.has(node)) return;
        tracked.delete(node);
        tracked.add(node);
        if (tracked.size > 6) tracked.delete(tracked.values().next().value);
    }
    document.addEventListener('scroll', (event) => remember(event.target), {
        capture: true,
        passive: true,
        signal: scope.signal,
    });
    function bounds(container: Element | null) {
        if (!container) return { top: 0, left: 0, right: innerWidth, bottom: innerHeight };
        return container.getBoundingClientRect();
    }
    function anchor(container: Element | null): TwinAnchor | null {
        const box = bounds(container);
        const left = Math.max(0, box.left),
            right = Math.min(innerWidth, box.right);
        const top = Math.max(0, box.top),
            bottom = Math.min(innerHeight, box.bottom);
        if (right - left < 8 || bottom - top < 8) return null;
        const x = Math.round((left + right) / 2),
            y = Math.round(top + Math.min(32, (bottom - top) / 3));
        for (const hit of document.elementsFromPoint(x, y).slice(0, 8)) {
            let node = hit;
            while (element(node) && node !== container) {
                if (safeId(node)) {
                    let parent = node.parentElement;
                    while (
                        element(parent) &&
                        parent !== container &&
                        parent.scrollHeight <= parent.clientHeight + 1
                    )
                        parent = parent.parentElement;
                    if (
                        (container ? parent === container : !element(parent)) &&
                        node.scrollHeight <= node.clientHeight + 2 &&
                        getComputedStyle(node).position !== 'fixed'
                    ) {
                        return [node.id, bounded(node.getBoundingClientRect().top - box.top)];
                    }
                }
                node = node.parentElement;
            }
        }
        return null;
    }
    function snapshot() {
        let under = document.elementFromPoint(innerWidth / 2, innerHeight / 2);
        while (element(under)) {
            remember(under);
            under = under.parentElement;
        }
        const nodes = [];
        for (const node of tracked) {
            if (!node.isConnected) {
                tracked.delete(node);
                continue;
            }
            const path = locator(node);
            if (path)
                nodes.push({
                    path,
                    x: bounded(node.scrollLeft),
                    y: bounded(node.scrollTop),
                    anchor: anchor(node),
                });
        }
        return { anchor: anchor(null), nodes };
    }
    function move(container, x, y, mark) {
        const target = container || root;
        let anchored = false;
        if (mark) {
            const node = document.getElementById(mark[0]);
            if (node && (!container || container.contains(node))) {
                const diff = node.getBoundingClientRect().top - bounds(container).top - mark[1];
                y = bounded(target.scrollTop + diff);
                anchored = true;
            }
        }
        target.scrollTo({ left: x, top: y, behavior: 'instant' });
        return (
            (!mark || anchored) && Math.abs(target.scrollTop - y) < 2 && Math.abs(target.scrollLeft - x) < 2
        );
    }
    let pending = Boolean(saved),
        timer: number,
        until: number,
        stableSince = 0;
    function stop() {
        pending = false;
        clearTimeout(timer);
    }
    function apply() {
        if (!pending || location.href !== url || performance.now() >= until) {
            stop();
            return;
        }
        let ready = move(null, saved.x, saved.y, saved.detail?.anchor);
        for (const entry of saved.detail?.nodes || []) {
            const node = locate(entry.path);
            if (!node) {
                ready = false;
                continue;
            }
            remember(node);
            ready = move(node, entry.x, entry.y, entry.anchor) && ready;
            remember(node);
        }
        const now = performance.now();
        if (!ready) stableSince = 0;
        else if (!stableSince) stableSince = now;
        if (stableSince && now - stableSince >= 650) {
            stop();
            return;
        }
        timer = setTimeout(apply, 120);
    }
    for (const type of ['wheel', 'touchstart', 'pointerdown', 'keydown']) {
        addEventListener(
            type,
            (e) => {
                if (e.isTrusted) stop();
            },
            { capture: true, passive: true, signal: scope.signal },
        );
    }
    window[slot] = {
        sample: () =>
            pending || location.href !== url ? null : [url, bounded(scrollX), bounded(scrollY), snapshot()],
        dispose: () => {
            stop();
            scope.abort();
        },
    };
    if (saved) {
        until = performance.now() + 12000;
        apply();
    }
})(...TWIN_ARGUMENTS);
