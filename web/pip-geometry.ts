(video: HTMLVideoElement, send: (message: string) => void) => {
    const abort = new AbortController();
    const opts = { signal: abort.signal };
    const key = '--silune-pip-media-ratio';
    const previous = video.style.getPropertyValue(key);
    const priority = video.style.getPropertyPriority(key);
    let canvas: HTMLCanvasElement | undefined;
    let context: CanvasRenderingContext2D | null = null;
    let timer = 0;
    let lastSize = '';
    function stopTimer() {
        clearTimeout(timer);
        timer = 0;
    }
    function releaseBackdrop() {
        stopTimer();
        canvas?.remove();
        canvas = undefined;
        context = null;
    }
    function draw() {
        stopTimer();
        if (video.mediaKeys) {
            releaseBackdrop();
            return;
        }
        if (!context || !canvas || document.hidden || video.readyState < 2) return;
        try {
            context.drawImage(video, 0, 0, canvas.width, canvas.height);
        } catch {
            // Protected video can disallow drawing. Preserve normal playback and retry on a media event.
            return;
        }
        if (!video.paused && !video.ended && !video.seeking) timer = window.setTimeout(draw, 220);
    }
    function layout() {
        const width = video.videoWidth, height = video.videoHeight;
        if (!width || !height || !innerWidth || !innerHeight) {
            releaseBackdrop();
            return;
        }
        const size = width + 'x' + height;
        const changed = lastSize !== size;
        if (changed) {
            lastSize = size;
            video.style.setProperty(key, String(width / height), 'important');
            send('aeris-size-' + size);
        }
        const ratio = width / height;
        const gap = Math.max(innerWidth - innerHeight * ratio, innerHeight - innerWidth / ratio);
        if (video.mediaKeys || gap <= 1.5 / (devicePixelRatio || 1)) {
            releaseBackdrop();
            return;
        }
        if (!canvas) {
            canvas = document.createElement('canvas');
            canvas.dataset.silunePipAmbient = '';
            canvas.setAttribute('aria-hidden','true');
            document.body.append(canvas);
            context = canvas.getContext('2d', { alpha: false });
        } else if (!changed) {
            return;
        }
        canvas.width = Math.max(1, Math.round(64 * Math.min(1, ratio)));
        canvas.height = Math.max(1, Math.round(64 * Math.min(1, 1 / ratio)));
        draw();
    }
    window.addEventListener('resize', layout, opts);
    video.addEventListener('resize', layout, opts);
    for (const event of ['loadeddata','playing','seeked','pause']) video.addEventListener(event, draw, opts);
    document.addEventListener('visibilitychange', draw, opts);
    // The WebView covers the native client. Forward only genuine edge presses to the Windows sizing loop.
    const directions = ['w','e','n','nw','ne','s','sw','se'];
    const edges = document.createElement('div');
    edges.dataset.silunePipEdges = '';
    edges.setAttribute('aria-hidden','true');
    const shadow = edges.attachShadow({mode:'closed'});
    const style = document.createElement('style');
    style.textContent = SILUNE_RESIZE_CSS;
    shadow.append(style);
    for (const [index, direction] of directions.entries()) {
        const handle=document.createElement('div');
        handle.className=direction;
        handle.style.cursor=direction+'-resize';
        handle.addEventListener('pointerdown', event => {
            if (event.isTrusted && event.button === 0) {
                event.preventDefault();
                send('aeris-size-edge-'+(index+1));
            }
        },opts);
        shadow.append(handle);
    }
    document.body.append(edges);
    layout();
    return () => {
        abort.abort();
        releaseBackdrop();
        edges.remove();
        if (previous) video.style.setProperty(key, previous, priority);
        else video.style.removeProperty(key);
    };
};
