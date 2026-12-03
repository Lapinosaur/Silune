(() => {
    if (!navigator.mediaDevices) return;
    const key: unique symbol = Symbol.for("silune.captureInUse");
    const page = window as typeof window & { [key]?: () => boolean };
    if (page[key]) return;

    // Weak references observe live tracks without extending microphone or camera access.
    const tracks = new Set<WeakRef<MediaStreamTrack>>();
    const interrupted = new WeakSet<MediaStreamTrack>();
    let hidden = false;
    let generation = 0;
    let pending = 0;
    if (PEEK_CAPTURE) {
        Object.defineProperty(window, Symbol.for("silune.peekCapture"), { value: (hide: boolean) => {
            if (hidden === hide) return;
            hidden = hide;
            if (hide) generation++;
            for (const ref of tracks) {
                const track = ref.deref();
                if (!track || track.readyState !== "live") { tracks.delete(ref); continue; }
                if (hide && track.enabled) {
                    interrupted.add(track);
                    track.enabled = false;
                } else if (!hide && interrupted.delete(track)) {
                    track.enabled = true;
                }
            }
        }});
    }
    const inUse = () => {
        let recording = pending > 0;
        for (const ref of tracks) {
            if (ref.deref()?.readyState === "live") recording = true;
            else tracks.delete(ref);
        }
        return recording;
    };
    Object.defineProperty(page, key, { value: inUse });
    for (const name of ["getUserMedia", "getDisplayMedia"] as const) {
        const descriptor = Object.getOwnPropertyDescriptor(MediaDevices.prototype, name);
        if (!descriptor?.configurable || typeof descriptor.value !== "function") continue;
        const acquire = descriptor.value;
        Object.defineProperty(MediaDevices.prototype, name, {
            ...descriptor,
            value: function (this: MediaDevices, ...args: unknown[]): Promise<MediaStream> {
                if (hidden) return Promise.reject(new DOMException("The link preview is hidden.", "NotAllowedError"));
                const started = generation;
                const request: Promise<MediaStream> = Reflect.apply(acquire, this, args);
                pending++;
                return request.then(
                    stream => {
                        pending--;
                        if (started !== generation) {
                            stream.getTracks().forEach(track => track.stop());
                            throw new DOMException("The link preview was hidden during capture setup.", "NotAllowedError");
                        }
                        inUse();
                        for (const track of stream.getTracks()) tracks.add(new WeakRef(track));
                        return stream;
                    },
                    error => {
                        pending--;
                        throw error;
                    },
                );
            },
        });
    }
})();
