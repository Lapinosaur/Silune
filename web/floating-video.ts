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
            Math.min(old.seekable.end(end), old.currentTime + (command === 'rewind' ? -10 : 10)),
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
    const send = (s: string) => {
        if (window === top) window.chrome?.webview?.postMessage(s);
        else parent.postMessage({ siluneFloat: s }, '*');
    };
    const video = command === 'handover' ? document.pictureInPictureElement : videos[0];
    if (!(video instanceof HTMLVideoElement)) {
        if (command !== 'check') send('aeris-float-gone');
        return false;
    }
    if (command === 'check') return [video.videoWidth, video.videoHeight];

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
    document.body.append(track);
    const disposeGeometry = (SILUNE_MOUNT_GEOMETRY)(video, send);
    const previousControls = video.controls;
    video.controls = false;
    const dispose = SILUNE_MOUNT_CONTROLS(video, track, send);
    const disposeCaptions = SILUNE_MOUNT_CAPTIONS(video, track);
    const sheet = new CSSStyleSheet();
    const gone = new MutationObserver(() => {
        if (!video.isConnected) {
            gone.disconnect();
            send('aeris-float-gone');
        }
    });
    gone.observe(document.body, { childList: true, subtree: true });
    const pageHidden = () => send('aeris-float-gone');
    window.addEventListener('pagehide', pageHidden, { once: true });


    style.addEventListener(
        'aeris-float-restore',
        () => {
            gone.disconnect();
            disposeGeometry();
            window.removeEventListener('pagehide', pageHidden);
            disposeCaptions();
            dispose();
            video.controls = previousControls;
            document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
        },
        { once: true },
    );
    let accumulatedX = 0,
        accumulatedY = 0,
        began = 0,
        previous = 0,
        blockedUntil = 0;
    const flick = (event: WheelEvent) => {
        if (!event.isTrusted || event.ctrlKey || event.timeStamp < blockedUntil) return;
        if (event.timeStamp - previous > 140 || event.timeStamp - began > 300) {
            accumulatedX = 0;
            accumulatedY = 0;
            began = event.timeStamp;
        }
        previous = event.timeStamp;
        const scale =
            event.deltaMode === WheelEvent.DOM_DELTA_LINE
                ? 16
                : event.deltaMode === WheelEvent.DOM_DELTA_PAGE
                  ? window.innerHeight
                  : 1;
        accumulatedX += event.deltaX * scale;
        accumulatedY += event.deltaY * scale;
        const x = Math.abs(accumulatedX),
            y = Math.abs(accumulatedY);
        if (Math.hypot(x, y) >= 48 && previous - began < 260) {
            const horizontal = x >= y * 0.4 ? (accumulatedX > 0 ? 'e' : 'w') : '',
                vertical = y >= x * 0.4 ? (accumulatedY > 0 ? 's' : 'n') : '';
            send('aeris-float-' + horizontal + vertical);
            accumulatedX = 0;
            accumulatedY = 0;
            blockedUntil = previous + 350;
        }
    };
    document.addEventListener('wheel', flick, { passive: true, capture: true });
    style.addEventListener('aeris-float-restore', () => document.removeEventListener('wheel', flick, true), {
        once: true,
    });
    sheet.replaceSync(SILUNE_VIDEO_CSS);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    if (command === 'handover') void document.exitPictureInPicture().catch(() => send('aeris-float-gone'));
    return true;
})();
