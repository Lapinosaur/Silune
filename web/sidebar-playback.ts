declare const PLAYER_COMMAND: 'pause' | 'resume' | 'forget';
(() => {
    const key = Symbol.for('silune.player.held');
    const register = Symbol.for('silune.player.collect');
    type Source = { connected: boolean; url: string; stream: HTMLMediaElement["srcObject"] };
    type Held = { media: Map<HTMLMediaElement, Source>; contexts: Set<AudioContext> };
    const page = window as Window & { [key]?: Held; [register]?: (objects: (AudioContext | HTMLMediaElement)[]) => void };
    const previous = page[key];
    if (PLAYER_COMMAND === 'pause') {
        if (previous) return;
        const held: Held = { media: new Map(), contexts: new Set() };
        page[key] = held;
        const pause = (media: HTMLMediaElement) => {
            if (media.paused || media.ended || held.media.has(media)) return;
            held.media.set(media, { connected: media.isConnected, url: media.currentSrc, stream: media.srcObject });
            media.pause();
        };
        const visit = (root: Document | ShadowRoot) => {
            root.querySelectorAll<HTMLMediaElement>('audio,video').forEach(pause);
            for (const element of root.querySelectorAll('*')) {
                if (element.shadowRoot) visit(element.shadowRoot);
            }
        };
        visit(document);
        page[register] = objects => {
            for (const obj of objects) {
                if (obj instanceof HTMLMediaElement) {
                    // The heap also exposes constructor prototypes without a media backing object.
                    try { pause(obj); } catch { continue; }
                }
                else if (obj instanceof AudioContext && obj.state === 'running') {
                    held.contexts.add(obj);
                    void obj.suspend().catch(() => held.contexts.delete(obj));
                }
            }
        };
        return;
    }
    delete page[key];
    delete page[register];
    if (!previous || PLAYER_COMMAND !== 'resume') return;
    for (const [el, source] of previous.media) {
        if ((el.isConnected || !source.connected) && el.currentSrc === source.url && el.srcObject === source.stream && el.paused && !el.ended) {
            void el.play().catch(() => {});
        }
    }
    for (const ctx of previous.contexts) {
        if (ctx.state === 'suspended') void ctx.resume().catch(() => {});
    }
})();
