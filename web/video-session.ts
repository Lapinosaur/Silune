declare const SILUNE_VIDEO_ACTION: string;
declare const SILUNE_VIDEO_SOURCE: string | null;
declare const SILUNE_VIDEO_TOKEN: number;
declare const SILUNE_VIDEO_POSITION: {
    time: number;
    playing: boolean;
    muted: boolean;
    volume: number;
    rate: number;
} | null;
(async () => {
    const key: unique symbol = Symbol.for("silune.videoSession");
    type Session = {
        token: number;
        video: HTMLVideoElement;
        src: string;
        abort: AbortController;
        owned: boolean;
        interrupt: boolean;
        guard?: () => void;
        originalPlaying?: boolean;
    };
    const world = window as Window & {
        [key]?: Session;
    };
    const session = world[key];
    const valid = (s: Session) => s.video.isConnected && s.video.currentSrc === s.src &&
        !s.video.mediaKeys && !s.video.srcObject && !Array.from(s.video.textTracks).some(t => t.mode === "showing");
    if (SILUNE_VIDEO_ACTION === "prepare") {
        const videos = [...document.querySelectorAll("video")].filter(v => v.videoWidth && v.readyState >= 2 &&
            (!SILUNE_VIDEO_SOURCE || v.currentSrc === SILUNE_VIDEO_SOURCE) && !v.ended && v.offsetWidth && v.offsetHeight).sort((a, b) => Number(a.paused) - Number(b.paused) ||
            b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight);
        const v = videos[0];
        if (!v || v.mediaKeys || v.srcObject || !Number.isFinite(v.duration) || !v.currentSrc ||
            navigator.serviceWorker?.controller || Array.from(v.textTracks).some(t => t.mode === "showing"))
            return null;
        const url = new URL(v.currentSrc);
        if (!["https:", "http:"].includes(url.protocol) || url.origin !== location.origin ||
            url.username || url.password || url.search || url.hash)
            return null;
        session?.abort.abort();
        const s: Session = { token: SILUNE_VIDEO_TOKEN, video: v, src: v.currentSrc,
            abort: new AbortController(), owned: false, interrupt: false };
        world[key] = s;
        const timeout = setTimeout(() => s.abort.abort(), 10000);
        try {
            const reply = await fetch(url, { credentials: "omit", mode: "same-origin", redirect: "error",
                referrerPolicy: "no-referrer", signal: s.abort.signal, cache: "no-store" });
            if (!reply.ok || reply.status !== 200 || !reply.body || reply.url !== url.href)
                return null;
            const type = (reply.headers.get("content-type") || "").split(";")[0].trim().toLowerCase();
            if (type !== "video/mp4" && type !== "video/webm")
                return null;
            const limit = 16 * 1024 * 1024;
            if (Number(reply.headers.get("content-length")) > limit)
                return null;
            const reader = reply.body.getReader();
            const parts: ArrayBuffer[] = [];
            let size = 0;
            for (;;) {
                const part = await reader.read();
                if (part.done)
                    break;
                size += part.value.length;
                if (size > limit || world[key] !== s || !valid(s)) {
                    await reader.cancel();
                    return null;
                }
                parts.push(part.value.slice().buffer);
            }
            const encoded = await new Promise<string>((resolve, reject) => {
                const read = new FileReader();
                read.onload = () => resolve((read.result as string).split(",")[1]);
                read.onerror = () => reject(read.error);
                read.readAsDataURL(new Blob(parts, { type }));
            });
            return world[key] === s && valid(s) ? encoded : null;
        }
        finally {
            clearTimeout(timeout);
            s.abort.abort();
        }
    }
    if (!session || session.token !== SILUNE_VIDEO_TOKEN)
        return null;
    const v = session.video;
    if (SILUNE_VIDEO_ACTION === "restore") {
        session.abort.abort();
        if (session.guard)
            v.removeEventListener("play", session.guard);
        delete world[key];
        if (!session.owned || !v.isConnected || v.currentSrc !== session.src)
            return null;
        const p = SILUNE_VIDEO_POSITION;
        if (p) {
            if (v.seekable.length)
                v.currentTime = Math.min(Math.max(v.seekable.start(0), p.time), v.seekable.end(v.seekable.length - 1));
            v.muted = p.muted;
            v.volume = p.volume;
            v.playbackRate = p.rate;
        }
        if (p ? p.playing : session.originalPlaying) {
            try {
                await v.play();
            }
            catch {
                v.controls = true;
            }
        }
        else {
            v.pause();
        }
        return true;
    }
    if (!valid(session) || session.interrupt)
        return null;
    if (SILUNE_VIDEO_ACTION === "check")
        return true;
    if (SILUNE_VIDEO_ACTION === "take") {
        const p = { duration: v.duration, time: v.currentTime, playing: !v.paused, muted: v.muted, volume: v.volume, rate: v.playbackRate };
        session.originalPlaying = p.playing;
        session.owned = true;
        v.pause();
        session.guard = () => { v.pause(); session.interrupt = true; };
        v.addEventListener("play", session.guard);
        return p;
    }
    return null;
})();
