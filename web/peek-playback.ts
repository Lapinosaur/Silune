(() => {
    const state = Symbol.for('silune.peekPlayback');
    const page = window as Window & { [state]?: { playing: Set<HTMLMediaElement>; listener: AbortController } };
    const capture = Symbol.for("silune.peekCapture");
    (window as Window & { [capture]?: (hidden: boolean) => void })[capture]?.(PEEK_HIDDEN);
    if (PEEK_HIDDEN) {
        if (page[state]) return;
        const playing = new Set<HTMLMediaElement>();
        const listener = new AbortController();
        page[state] = {playing, listener};
        const pause = (media: HTMLMediaElement) => {
            if (media.paused || media.ended) return;
            playing.add(media);
            media.pause();
        };
        document.addEventListener('play', (event) => {
            if (event.target instanceof HTMLMediaElement) pause(event.target);
        }, {capture: true, signal: listener.signal});
        document.querySelectorAll<HTMLMediaElement>('audio, video').forEach(pause);
    } else {
        const saved = page[state];
        delete page[state];
        if (!saved) return;
        saved.listener.abort();
        for (const media of saved.playing) {
            if (media.isConnected && media.paused && !media.ended) {
                void media.play().catch(() => {});
            }
        }
    }
})();
