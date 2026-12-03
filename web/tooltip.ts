((root: Document | ShadowRoot, signal?: AbortSignal) => {
    type Tooltip = { dismiss(): void; toggle(control: HTMLElement): void };
    // Each compiled page or overlay can install the same delegated component.
    const owner = root as typeof root & { __siluneTooltip?: Tooltip };
    if (owner.__siluneTooltip) return owner.__siluneTooltip;
    const host = root instanceof Document ? root.body || root.documentElement : root;
    const tip = document.createElement('span');
    tip.className = 'silune-tooltip';
    tip.setAttribute('role', 'tooltip');
    tip.popover = 'manual';
    let id = 'silune-tooltip';
    for (let n = 2; root.getElementById(id); n++) id = 'silune-tooltip-' + n;
    tip.id = id;
    let anchor: HTMLElement | undefined;
    let pointed: HTMLElement | undefined;
    let focused: HTMLElement | undefined;
    let pinned = false;
    let showTimer = 0;
    let hideTimer = 0;
    let frame = 0;
    let bubbleHovered = false;
    const events = { signal };
    const capture = { capture: true, signal };
    const scrollEvents = { capture: true, passive: true, signal };
    const edge = 8;

    function unbind() {
        if (!anchor) return;
        const remaining = (anchor.getAttribute('aria-describedby') ?? '').split(/\s+/).filter(token => token && token !== id);
        if (remaining.length) anchor.setAttribute('aria-describedby', remaining.join(' '));
        else anchor.removeAttribute('aria-describedby');
        anchor = undefined;
    }
    function dismiss() {
        clearTimeout(showTimer);
        clearTimeout(hideTimer);
        cancelAnimationFrame(frame);
        frame = 0;
        if (tip.matches(':popover-open')) tip.hidePopover();
        mutations.disconnect();
        unbind();
        pinned = false;
        bubbleHovered = false;
    }
    function place() {
        frame = 0;
        if (!anchor) return;
        const label = anchor.dataset.tip?.trim();
        if (!anchor.isConnected || !label || anchor.matches(':disabled') || !anchor.getClientRects().length) { dismiss(); return; }
        const bounds = anchor.getBoundingClientRect();
        const viewport = window.visualViewport;
        const left = viewport?.offsetLeft ?? 0;
        const top = viewport?.offsetTop ?? 0;
        const width = viewport?.width ?? innerWidth;
        const height = viewport?.height ?? innerHeight;
        if (bounds.right <= left || bounds.left >= left + width || bounds.bottom <= top || bounds.top >= top + height) {
            dismiss();
            return;
        }
        if (tip.textContent !== label) tip.textContent = label;
        tip.style.maxWidth = Math.max(1, Math.min(260, width - edge * 2)) + 'px';
        const box = tip.getBoundingClientRect();
        const x = Math.max(left + edge, Math.min((bounds.left + bounds.right - box.width) / 2, left + width - box.width - edge));
        const below = bounds.bottom + edge;
        const y = below + box.height <= top + height - edge ? below : bounds.top - box.height - edge;
        tip.style.left = x + 'px';
        tip.style.top = Math.max(top + edge, Math.min(y, top + height - box.height - edge)) + 'px';
    }
    function schedulePlace() {
        if (anchor && !frame) frame = requestAnimationFrame(place);
    }
    const mutations = new MutationObserver(schedulePlace);
    function show(control: HTMLElement) {
        clearTimeout(showTimer);
        clearTimeout(hideTimer);
        if (!control.isConnected || !control.dataset.tip?.trim() || control.matches(':disabled')) return;
        if (anchor !== control) {
            unbind();
            pinned = false;
            anchor = control;
            const ids = control.getAttribute('aria-describedby')?.split(/\s+/).filter(Boolean) ?? [];
            if (!ids.includes(id)) ids.push(id);
            control.setAttribute('aria-describedby', ids.join(' '));
        }
        if (!tip.isConnected) host.appendChild(tip);
        if (!tip.matches(':popover-open')) tip.showPopover();
        place();
        if (anchor) mutations.observe(host, { childList: true, subtree: true, attributes: true, attributeFilter: ['data-tip','hidden','disabled'] });
    }
    function controlAt(event: Event) {
        for (const item of event.composedPath()) {
            if (item === root) break;
            if (item instanceof Node && item.getRootNode() !== root) return;
            if (item instanceof HTMLElement && item.dataset.tip) return item;
            // A child's own actionable control takes precedence over a parent's drag hint.
            if (item instanceof HTMLElement && item.matches('button,a[href],input,select')) return;
        }
        return undefined;
    }
    function leave() {
        clearTimeout(showTimer);
        clearTimeout(hideTimer);
        if (!pinned && anchor && anchor !== focused) {
            hideTimer = window.setTimeout(() => { if (anchor !== pointed && !bubbleHovered) dismiss(); }, 120);
        }
    }
    root.addEventListener('pointerover', (event: PointerEvent) => {
        if (event.pointerType === 'touch') return;
        const next = controlAt(event);
        if (pointed === next) return;
        pointed = next;
        clearTimeout(showTimer);
        if (next) {
            clearTimeout(hideTimer);
            if (anchor !== next) showTimer = window.setTimeout(() => show(next), 350);
        } else leave();
    }, events);
    root.addEventListener('pointerout', (event: PointerEvent) => {
        if (pointed && !(event.relatedTarget instanceof Node && pointed.contains(event.relatedTarget))) {
            pointed = undefined;
            leave();
        }
    }, events);
    tip.addEventListener('pointerenter', () => { bubbleHovered = true; clearTimeout(hideTimer); }, events);
    tip.addEventListener('pointerleave', () => { bubbleHovered = false; leave(); }, events);
    root.addEventListener('focusin', event => {
        const control = controlAt(event);
        focused = control?.matches(':focus-visible') ? control : undefined;
        if (focused) show(focused);
    }, events);
    root.addEventListener('focusout', event => {
        if (controlAt(event) === anchor) dismiss();
        focused = undefined;
    }, events);
    window.addEventListener('pointerdown', event => {
        if (anchor && !event.composedPath().includes(anchor) && !event.composedPath().includes(tip)) dismiss();
    }, capture);
    window.addEventListener('keydown', event => {
        if (event.key === 'Escape') {
            if (anchor) event.preventDefault();
            dismiss();
        }
    }, capture);
    window.addEventListener('blur', dismiss, events);
    root.addEventListener('scroll', schedulePlace, scrollEvents);
    if (root instanceof ShadowRoot) window.addEventListener('scroll', schedulePlace, scrollEvents);
    window.addEventListener('resize', schedulePlace, events);
    window.visualViewport?.addEventListener('resize', schedulePlace, events);
    window.visualViewport?.addEventListener('scroll', schedulePlace, events);
    document.addEventListener('visibilitychange', () => { if (document.hidden) dismiss(); }, events);
    const controller = {
        dismiss,
        toggle(control: HTMLElement) {
            if (control.getRootNode() !== root || signal?.aborted) return;
            if (anchor === control && pinned) dismiss();
            else { show(control); pinned = anchor === control; }
        }
    };
    if (!signal?.aborted) {
        owner.__siluneTooltip = controller;
        signal?.addEventListener('abort', () => {
            dismiss();
            tip.remove();
            delete owner.__siluneTooltip;
        }, { once: true });
    }
    return controller;
})
