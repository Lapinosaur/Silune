declare function siluneReadingPosition(percent: string): void;

(() => {
    if (window !== top || !/^https?:$/.test(location.protocol)) return;
    const installed = Symbol.for('silune.readingProgress');
    if (window[installed]) return;
    window[installed] = true;
    let container: HTMLElement | null = null;
    let last = -1;
    let pending = false;
    const observer = new ResizeObserver(schedule);

    function observe() {
        observer.disconnect();
        for (const node of [document.documentElement, document.body, container, container?.firstElementChild]) {
            if (node) observer.observe(node);
        }
    }

    function measure() {
        pending = false;
        if (document.hidden) return;
        if (container && (!container.isConnected || container.clientHeight === 0)) {
            container = null;
            observe();
        }
        const element = container || document.scrollingElement;
        if (!element) return;
        const range = element.scrollHeight - element.clientHeight;
        const percent = range > 1 ? Math.min(100, Math.max(0, Math.round(100 * element.scrollTop / range))) : 0;
        if (last !== percent) {
            last = percent;
            siluneReadingPosition(String(percent));
        }
    }
    function schedule() {
        if (!pending && !document.hidden) {
            pending = true;
            requestAnimationFrame(measure);
        }
    }

    document.addEventListener('scroll', (event) => {
        const target = event.target;
        if (target === document) {
            if (container) { container = null; observe(); }
        } else if (target instanceof HTMLElement && target !== container) {
            // Follow a page-sized reading pane, ignoring chat widgets and small scroll boxes.
            if (target.matches('input, textarea, select') || target.isContentEditable ||
                target.clientHeight < innerHeight * 0.6 || target.clientWidth < innerWidth * 0.5) return;
            container = target;
            observe();
        }
        schedule();
    }, { capture: true, passive: true });
    document.addEventListener('DOMContentLoaded', () => { observe(); schedule(); }, { once: true });
    document.addEventListener('visibilitychange', schedule);
    addEventListener('pageshow', schedule);
    addEventListener('resize', schedule, { passive: true });
    if (document.readyState !== 'loading') { observe(); schedule(); }
})();
