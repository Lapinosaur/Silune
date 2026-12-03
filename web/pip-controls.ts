(video: HTMLVideoElement, host: HTMLElement, send: (s: string) => void) => {
    const root = host.attachShadow({ mode: 'open' });
    const css = new CSSStyleSheet();
    css.replaceSync(SILUNE_PIP_STYLE);
    root.adoptedStyleSheets = [css];
    const abort = new AbortController();
    const options = { signal: abort.signal };
    const icons = {
        Play: '<path fill="currentColor" stroke="none" d="M8 4.5a1 1 0 0 1 1.5-.86l11 7.5a1 1 0 0 1 0 1.72l-11 7.5A1 1 0 0 1 8 19.5z"/>',
        Pause: '<rect x="6" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/><rect x="14" y="4" width="4" height="16" rx="1" fill="currentColor" stroke="none"/>',
        Mute: '<path d="M3 9h4l5-4v14l-5-4H3z M16 8q4 4 0 8 M19 5q7 7 0 14"/>',
        Unmute: '<path d="M3 9h4l5-4v14l-5-4H3z M16 9l5 6m0-6-5 6"/>',
        'Back 10 seconds': '<path d="M4 8a9 9 0 1 1-1 7 M4 3v5h5"/><text x="12" y="15">10</text>',
        'Forward 10 seconds': '<path d="M20 8a9 9 0 1 0 1 7m-1-12v5h-5"/><text x="12" y="15">10</text>',
        'Return to tab':
            '<path d="M11 4H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-5 M15 3h6v6m0-6-10 10"/>',
        'Close player': '<path d="m6 6 12 12M18 6 6 18"/>',
    };
    type Name = keyof typeof icons;
    const group = document.createElement('section');
    group.setAttribute('role', 'group');
    group.setAttribute('aria-label', 'Video controls');
    root.append(group);
    function part(cls: string, parent: HTMLElement) {
        const element = document.createElement('div');
        element.className = cls;
        parent.append(element);
        return element;
    }
    function label(button: HTMLButtonElement, name: Name) {
        if (button.getAttribute('aria-label') === name) return;
        button.setAttribute('aria-label', name);
        button.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true">' + icons[name] + '</svg>';
    }
    function button(parent: HTMLElement, name: Name, click: () => void) {
        const b = document.createElement('button');
        b.type = 'button';
        label(b, name);
        b.addEventListener('click', click, options);
        parent.append(b);
        return b;
    }
    function range(parent: HTMLElement, name: string, max: number) {
        const input = document.createElement('input');
        input.type = 'range';
        input.min = '0';
        input.max = String(max);
        input.setAttribute('aria-label', name);
        parent.append(input);
        return input;
    }
    function time(t: number) {
        const n = Math.floor(Number.isFinite(t) ? Math.max(0, t) : 0);
        const hm =
            n >= 3600
                ? Math.floor(n / 3600) + ':' + String(Math.floor(n / 60) % 60).padStart(2, '0')
                : Math.floor(n / 60);
        return hm + ':' + String(n % 60).padStart(2, '0');
    }
    const top = part('top', group),
        grip = part('grip', top);
    grip.addEventListener(
        'pointerdown',
        (e) => {
            if (e.button === 0) send('aeris-float-drag');
        },
        options,
    );
    button(top, 'Return to tab', () => send('aeris-float-return'));
    button(top, 'Close player', () => send('aeris-float-close')).className = 'close';
    top.append(grip);
    const bottom = part('bottom', group),
        timeline = part('timeline', bottom);
    const seek = range(timeline, 'Seek', 0);
    seek.step = 'any';
    const bubble = part('bubble', timeline);
    bubble.setAttribute('aria-hidden', 'true');
    const thumbnail = document.createElement('video');
    thumbnail.dataset.pipThumbnail = '';
    thumbnail.muted = true;
    thumbnail.playsInline = true;
    thumbnail.preload = 'metadata';
    thumbnail.disablePictureInPicture = true;
    const stamp = document.createElement('output');
    bubble.append(thumbnail, stamp);
    const row = part('row', bottom);
    function windowRange() {
        if (video.seekable.length)
            return [video.seekable.start(0), video.seekable.end(video.seekable.length - 1)];
        return [0, Number.isFinite(video.duration) ? video.duration : 0];
    }
    function move(delta: number) {
        const [start, end] = windowRange();
        if (end > start) video.currentTime = Math.min(end, Math.max(start, video.currentTime + delta));
    }
    const back = button(row, 'Back 10 seconds', () => move(-10));
    const playback = button(row, 'Play', () => {
        if (video.paused) void video.play().catch(() => {});
        else video.pause();
    });
    const forward = button(row, 'Forward 10 seconds', () => move(10));
    const clock = part('clock', row);
    const sound = part('sound', row),
        volume = range(sound, 'Volume', 100);
    const mute = button(sound, 'Mute', () => {
        if (video.volume === 0) {
            video.volume = 1;
            video.muted = false;
        } else video.muted = !video.muted;
    });
    let target = 0,
        hovering = false,
        previewTimer = 0;
    function setPreview() {
        if (!hovering || video.mediaKeys || video.srcObject || !/^https?:/i.test(video.currentSrc)) {
            bubble.removeAttribute('data-image');
            if (thumbnail.hasAttribute('src')) {
                thumbnail.removeAttribute('src');
                thumbnail.load();
            }
            return;
        }
        if (thumbnail.getAttribute('src') !== video.currentSrc) {
            bubble.removeAttribute('data-image');
            if (video.crossOrigin !== null) thumbnail.crossOrigin = video.crossOrigin;
            thumbnail.src = video.currentSrc;
            return;
        }
        if (thumbnail.readyState < 1 || thumbnail.seeking || thumbnail.error) return;
        if (Math.abs(thumbnail.currentTime - target) > 0.12) {
            bubble.removeAttribute('data-image');
            try {
                thumbnail.currentTime = target;
            } catch {
                /* Live media can expire between requests. */
            }
        } else if (thumbnail.readyState >= 2) bubble.setAttribute('data-image', '');
    }
    for (const event of ['loadedmetadata', 'loadeddata', 'seeked'])
        thumbnail.addEventListener(event, setPreview, options);
    thumbnail.addEventListener('error', () => bubble.removeAttribute('data-image'), options);
    function point(clientX: number) {
        const r = seek.getBoundingClientRect(),
            f = Math.min(1, Math.max(0, (clientX - r.left) / r.width));
        const [start, end] = windowRange();
        if (end <= start) return;
        hovering = true;
        target = start + f * (end - start);
        bubble.classList.add('show');
        stamp.textContent = time(target);
        bubble.style.setProperty('--x', f * r.width + 'px');
        window.clearTimeout(previewTimer);
        previewTimer = window.setTimeout(setPreview, 55);
    }
    function dismiss() {
        hovering = false;
        window.clearTimeout(previewTimer);
        bubble.classList.remove('show');
        bubble.removeAttribute('data-image');
    }
    seek.addEventListener('pointermove', (e) => point(e.clientX), options);
    seek.addEventListener('pointerenter', (e) => point(e.clientX), options);
    seek.addEventListener('pointerleave', dismiss, options);
    seek.addEventListener('blur', dismiss, options);
    seek.addEventListener(
        'input',
        () => {
            const [start, end] = windowRange();
            if (end > start) video.currentTime = Math.max(start, Math.min(end, seek.valueAsNumber));
        },
        options,
    );
    seek.addEventListener(
        'keydown',
        (e) => {
            if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
            const [start, end] = windowRange();
            switch (e.key) {
                case 'ArrowLeft':
                case 'ArrowDown': move(-5); break;
                case 'ArrowRight':
                case 'ArrowUp': move(5); break;
                case 'Home': video.currentTime = start; break;
                case 'End': video.currentTime = end; break;
                default: return;
            }
            e.preventDefault();
        },
        options,
    );
    volume.addEventListener(
        'input',
        () => {
            video.volume = volume.valueAsNumber / 100;
            video.muted = false;
        },
        options,
    );
    let idle = 0, lastActivity = 0;
    const idleDelay = 2600;
    function fadeWhenQuiet() {
        idle = 0;
        const remaining = lastActivity + idleDelay - performance.now();
        if (video.paused) return;
        if (remaining > 0) idle = window.setTimeout(fadeWhenQuiet, remaining);
        else group.setAttribute('data-idle', '');
    }
    function wake() {
        lastActivity = performance.now();
        if (group.hasAttribute('data-idle')) group.removeAttribute('data-idle');
        if (!idle && !video.paused) idle = window.setTimeout(fadeWhenQuiet, idleDelay);
    }
    document.addEventListener('pointermove', wake, { ...options, passive: true });
    group.addEventListener('focusin', wake, options);
    document.addEventListener(
        'keydown',
        (e) => {
            if (e.key === 'Escape') {
                e.preventDefault();
                send('aeris-float-close');
            }
        },
        options,
    );
    function update() {
        label(playback, video.paused ? 'Play' : 'Pause');
        label(mute, video.muted || video.volume === 0 ? 'Unmute' : 'Mute');
        const [start, end] = windowRange(),
            position = video.currentTime;
        seek.disabled = back.disabled = forward.disabled = end <= start;
        const f = end > start ? Math.max(0, Math.min(1, (position - start) / (end - start))) : 0;
        seek.min = String(start);
        seek.max = String(end);
        seek.value = String(position);
        seek.style.setProperty('--fill', f * 100 + '%');
        clock.textContent = Number.isFinite(video.duration)
            ? time(position) + ' / ' + time(video.duration)
            : 'Live';
        seek.setAttribute('aria-valuetext', Number.isFinite(video.duration)
            ? time(position) + ' of ' + time(video.duration) : time(position));
        volume.value = String(Math.round((video.muted ? 0 : video.volume) * 100));
        volume.style.setProperty('--fill', volume.value + '%');
        volume.setAttribute('aria-valuetext', volume.value + ' percent');
    }
    for (const event of [
        'play',
        'pause',
        'volumechange',
        'timeupdate',
        'durationchange',
        'loadedmetadata',
        'progress',
    ])
        video.addEventListener(event, update, options);
    for (const event of ['play', 'pause']) video.addEventListener(event, wake, options);
    update();
    wake();
    return () => {
        abort.abort();
        window.clearTimeout(idle);
        window.clearTimeout(previewTimer);
        thumbnail.removeAttribute('src');
        thumbnail.load();
        host.remove();
    };
};
