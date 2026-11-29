(() => {
    const command = 'PLAYER_COMMAND' as string;
    const styleId = 'aeris-floating-video-style';
    const selected = 'data-aeris-floating-video';
    const old = document.querySelector<HTMLVideoElement>('video[' + selected + ']');
    if (command === 'restore') {
        const sheet = document.getElementById(styleId);
        sheet?.dispatchEvent(new Event('aeris-float-restore'));
        sheet?.remove();
        old?.removeAttribute(selected);
        return true;
    }
    if (command === 'rewind' || command === 'forward') {
        if (!old || !old.seekable.length) return false;
        const end = old.seekable.length - 1;
        old.currentTime = Math.max(
            old.seekable.start(0),
            Math.min(old.seekable.end(end), old.currentTime + (command === 'rewind' ? -15 : 15)),
        );
        return true;
    }
    if (command === 'play' || command === 'mute') {
        if (!old) return false;
        if (command === 'mute') old.muted = !old.muted;
        else if (old.paused)
            return old.play().then(
                () => true,
                () => false,
            );
        else old.pause();
        return true;
    }
    const videos = Array.from(document.querySelectorAll('video'))
        .filter(
            (v) =>
                v.videoWidth > 0 &&
                v.readyState >= 1 &&
                !v.disablePictureInPicture &&
                (!AUTOMATIC || (!v.paused && !v.ended && !document.fullscreenElement)),
        )
        .sort(
            (a, b) =>
                Number(a.paused) - Number(b.paused) ||
                b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight,
        );
    if (!videos.length) return false;
    if (command === 'check') return true;
    const video = videos[0];
    old?.removeAttribute(selected);
    video.setAttribute(selected, '');
    let style = document.getElementById(styleId);
    if (!style) {
        style = document.createElement('style');
        style.id = styleId;
        document.head.append(style);
    }
    const track = document.createElement('div');
    track.dataset.aerisFloatTrack = '';
    track.setAttribute('role', 'progressbar');
    track.setAttribute('aria-label', 'Video progress');
    document.body.append(track);
    const progress = () => {
        const pct =
            Number.isFinite(video.duration) && video.duration > 0
                ? Math.min(100, Math.max(0, (video.currentTime * 100) / video.duration))
                : 0;
        track.style.setProperty('--aeris-progress', pct + '%');
        track.setAttribute('aria-valuenow', String(Math.round(pct)));
    };
    const notify = () =>
        window.chrome?.webview?.postMessage(
            'aeris-player-' + (video.paused ? '0' : '1') + (video.muted ? '1' : '0'),
        );
    const gone = new MutationObserver(() => {
        if (!video.isConnected) {
            gone.disconnect();
            window.chrome?.webview?.postMessage('aeris-float-gone');
        }
    });
    gone.observe(document.body, { childList: true, subtree: true });
    for (const event of ['play', 'pause', 'volumechange']) video.addEventListener(event, notify);
    for (const event of ['timeupdate', 'durationchange']) video.addEventListener(event, progress);
    notify();
    progress();
    style.addEventListener(
        'aeris-float-restore',
        () => {
            gone.disconnect();
            track.remove();
            for (const event of ['play', 'pause', 'volumechange']) video.removeEventListener(event, notify);
            for (const event of ['timeupdate', 'durationchange']) video.removeEventListener(event, progress);
        },
        { once: true },
    );
    let accumulatedX = 0,
        accumulatedY = 0,
        began = 0,
        previous = 0,
        blockedUntil = 0;
    const flick = (event: WheelEvent) => {
        if (!event.isTrusted || event.ctrlKey || event.deltaMode !== 0 || event.timeStamp < blockedUntil)
            return;
        if (event.timeStamp - previous > 140 || event.timeStamp - began > 300) {
            accumulatedX = 0;
            accumulatedY = 0;
            began = event.timeStamp;
        }
        previous = event.timeStamp;
        accumulatedX += event.deltaX;
        accumulatedY += event.deltaY;
        if (Math.abs(accumulatedX) > 48 && Math.abs(accumulatedY) > 24 && previous - began < 260) {
            const horizontal = accumulatedX > 0 ? 'e' : 'w',
                vertical = accumulatedY > 0 ? 's' : 'n';
            window.chrome?.webview?.postMessage('aeris-float-' + horizontal + vertical);
            accumulatedX = 0;
            accumulatedY = 0;
            blockedUntil = previous + 350;
        }
    };
    document.addEventListener('wheel', flick, { passive: true, capture: true });
    style.addEventListener('aeris-float-restore', () => document.removeEventListener('wheel', flick, true), {
        once: true,
    });
    style.textContent = `
      html,body { background:#000!important; margin:0!important; overflow:hidden!important }
      body * { visibility:hidden!important; pointer-events:none!important }
      body *:has(video[data-aeris-floating-video]) { transform:none!important; filter:none!important; perspective:none!important; contain:none!important; clip-path:none!important; overflow:visible!important; opacity:1!important; position:static!important }
      [data-aeris-float-track] { display:block!important; visibility:visible!important; position:fixed!important; left:0!important; right:0!important; bottom:0!important; height:3px!important; z-index:2147483647!important; background:linear-gradient(to right,#fff var(--aeris-progress,0%),#ffffff44 var(--aeris-progress,0%))!important }
      video[data-aeris-floating-video] { visibility:visible!important; pointer-events:auto!important; position:fixed!important; inset:0!important; z-index:2147483647!important; width:100vw!important; height:100vh!important; max-width:none!important; max-height:none!important; margin:0!important; object-fit:contain!important; background:#000!important }`;
    return true;
})();
