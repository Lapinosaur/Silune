((root: Document | ShadowRoot, invoke?: (keys:string)=>void, signal?:AbortSignal) => {
    const groups = Array.from(root.querySelectorAll<HTMLButtonElement>('button[data-silune-keys]'));
    if (!groups.length) return;
    const keys = new Set<HTMLElement>();
    const hints = BROWSER_TOOLTIP_WIDGET(root, signal);
    for (const group of groups) {
        const chord = group.dataset.siluneKeys!;
        group.classList.add('silune-keys');
        group.type = 'button';
        group.setAttribute('aria-label', chord);
        group.textContent = '';
        chord.split('+').forEach((key, index) => {
            if (index) {
                const plus = document.createElement('span');
                plus.className = 'plus';
                plus.textContent = '+';
                plus.setAttribute('aria-hidden', 'true');
                group.append(plus);
            }
            const cap = document.createElement('kbd');
            cap.textContent = key;
            group.append(cap);
            keys.add(cap);
        });
        group.addEventListener('click', event => {
            if (!event.isTrusted) return;
            if (invoke) { hints.dismiss(); invoke(chord); }
            else hints.toggle(group);
        }, {signal});
    }
    const held = new Set<string>();
    const displayed = new Set(Array.from(keys, cap=>cap.textContent!.toLowerCase()));
    function paint() {
        for (const cap of keys) cap.toggleAttribute('data-held', held.has(cap.textContent!.toLowerCase()));
    }
    function track(event: KeyboardEvent) {
        const raw = event.key.toLowerCase();
        const names: Record<string,string> = { control:'ctrl',escape:'esc',meta:'win',' ':'space' };
        const name = names[raw] ?? raw;
        if (!displayed.has(name)) return;
        if (event.type === 'keydown') held.add(name);
        else held.delete(name);
        paint();
    }
    function reset() { held.clear(); paint(); hints.dismiss(); }
    window.addEventListener('keydown',track,{capture:true,signal});
    window.addEventListener('keyup',track,{capture:true,signal});
    window.addEventListener('blur',reset,{signal});
    document.addEventListener('visibilitychange',() => { if (document.hidden) reset(); }, {signal});
});
