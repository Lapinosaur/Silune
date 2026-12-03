(() => {
    let child: HTMLIFrameElement | HTMLFrameElement;
    let sheet: CSSStyleSheet;
    const signal = 'silune-site-video-entered';
    const notify = () => {
        if (window !== top) parent.postMessage(signal, '*');
        else location.assign('https://silune.invalid/.well-known/video-window');
    };
    document.addEventListener(
        'enterpictureinpicture',
        (e) => {
            if (
                e.isTrusted &&
                e.target instanceof HTMLVideoElement &&
                document.pictureInPictureElement === e.target
            )
                notify();
        },
        true,
    );
    addEventListener('message', (e) => {
        if (e.data === signal) {
            const source = Array.from(
                document.querySelectorAll<HTMLIFrameElement | HTMLFrameElement>('iframe,frame'),
            ).find((frame) => frame.contentWindow === e.source);
            if (source) {
                child = source;
                notify();
            }
        } else if (
            sheet &&
            child?.contentWindow === e.source &&
            typeof e.data?.siluneFloat === 'string' &&
            /^(?:aeris-size-(?:[1-9]\d{0,4}x[1-9]\d{0,4}|edge-[1-8])|aeris-float-(?:gone|close|return|drag|[ew][ns]?|[ns]))$/.test(
                e.data.siluneFloat,
            )
        ) {
            if (window === top) window.chrome?.webview?.postMessage(e.data.siluneFloat);
            else parent.postMessage({ siluneFloat: e.data.siluneFloat }, '*');
        }
    });
    document.addEventListener('silune-pip-expand-frame', () => {
        if (!child?.isConnected || sheet) return;
        child.setAttribute('data-silune-pip-frame', '');
        sheet = new CSSStyleSheet();
        sheet.replaceSync(SILUNE_FRAME_CSS);
        document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
    });
    document.addEventListener('silune-pip-restore-frame', () => {
        if (sheet) document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
        child?.removeAttribute('data-silune-pip-frame');
        sheet = undefined;
        child = undefined;
    });
})();
