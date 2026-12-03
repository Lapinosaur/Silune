(video: HTMLVideoElement, host: HTMLElement) => {
    // The reparented WebView can lose the UA caption surface even when cues remain active.
    // Keep the site's track selection and clock, and paint its active text in our overlay.
    const player = video.closest(".video-js,.jwplayer,.plyr,.shaka-video-container,.html5-video-player,.dplayer,.art-video-player,[data-media-player],media-player");
    let scope = player ?? video.parentElement;
    if (!player) {
        while (scope?.parentElement && scope !== document.body) {
            const parent = scope.parentElement;
            if (parent.querySelectorAll("video:not([data-pip-thumbnail])").length !== 1) break;
            scope = parent;
        }
    }
    const root = host.shadowRoot;
    if (!scope || !root) return () => {};
    const selector = [
        ".vjs-text-track-display", ".jw-captions", ".plyr__captions",
        ".shaka-text-container", ".ytp-caption-window-container",
        ".dplayer-subtitle", ".art-subtitle", ".vds-captions", "media-captions",
        "[data-plyr=captions]",
    ].join(",");
    const overlay = document.createElement("div");
    overlay.className = "site-captions";
    overlay.dir = "auto";
    overlay.setAttribute("aria-hidden", "true");
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(SILUNE_CAPTION_CSS);
    root.adoptedStyleSheets = [...root.adoptedStyleSheets, sheet];
    root.append(overlay);
    const cueStyle = new CSSStyleSheet();
    cueStyle.replaceSync("video[data-silune-pip-cues]::cue {color:transparent!important;background:transparent!important;text-shadow:none!important}");
    document.adoptedStyleSheets = [...document.adoptedStyleSheets,cueStyle];
    const subscribed = new Set<TextTrack>();
    let scheduled = 0;
    let sources: HTMLElement[] = [];
    let dirty = true;
    let previous = "";
    function visible(element: HTMLElement) {
        for (let node: HTMLElement | null = element; node; node = node.parentElement) {
            if (node.hidden || node.getAttribute("aria-hidden") === "true") return false;
            const style = getComputedStyle(node);
            if (style.display === "none" || style.opacity === "0") return false;
            if (node === scope) break;
        }
        return true;
    }
    function captionText(source: HTMLElement): string {
        const fragments: string[] = [];
        function visit(node: Node) {
            if (node.nodeType === Node.TEXT_NODE) {
                fragments.push(node.textContent ?? "");
                return;
            }
            if (!(node instanceof HTMLElement) || node.hidden ||
                node.matches("script,style,rt,[aria-hidden=true]") || getComputedStyle(node).display === "none") return;
            if (node.tagName === "BR") {
                fragments.push("\n");
                return;
            }
            const line = node.matches("div,p,.caption-visual-line,.jw-text-track-cue,.shaka-text-wrapper,.plyr__caption,.vjs-text-track-cue");
            if (line) fragments.push("\n");
            node.childNodes.forEach(visit);
            if (line) fragments.push("\n");
        }
        source.childNodes.forEach(visit);
        return fragments.join("").replace(/[^\S\n]+/g, " ").split("\n")
            .map(line => line.trim()).filter(Boolean).join("\n");
    }
    function render() {
        scheduled = 0;
        if (dirty) {
            sources = Array.from(scope!.querySelectorAll<HTMLElement>(selector));
            dirty = false;
        }
        const lines: string[] = [];
        for (const track of subscribed) {
            if (track.mode !== "showing" || !track.activeCues) continue;
            for (const cue of Array.from(track.activeCues)) {
                if (!(cue instanceof VTTCue)) continue;
                const fragment = cue.getCueAsHTML();
                fragment.querySelectorAll("br").forEach(br => br.replaceWith("\n"));
                const line = fragment.textContent?.trim();
                if (line) lines.push(line);
            }
        }
        video.toggleAttribute("data-silune-pip-cues", lines.length > 0);
        const text = lines.join("\n") || sources.filter(visible).map(captionText).find(Boolean) || "";
        if (text === previous) return;
        previous = text;
        overlay.replaceChildren();
        if (text) {
            const span = document.createElement("span");
            span.textContent = text;
            overlay.append(span);
        }
    }
    function schedule() {
        if (!scheduled) scheduled = requestAnimationFrame(render);
    }
    const observer = new MutationObserver(records => {
        for (const record of records) {
            const target = record.target instanceof Element ? record.target : record.target.parentElement;
            if (record.type === "childList" && [...record.addedNodes,...record.removedNodes].some(node =>
                node instanceof Element && (node.matches(selector) || node.querySelector(selector)))) dirty = true;
            if (dirty || target && sources.some(source => source.contains(target) || target.contains(source))) {
                schedule();
            }
        }
    });
    observer.observe(scope, {subtree:true, childList:true, characterData:true, attributes:true,
        attributeFilter:["class","style","hidden","aria-hidden"]});
    function syncTracks() {
        const current = new Set(Array.from(video.textTracks).filter(t => t.kind === "captions" || t.kind === "subtitles"));
        for (const track of subscribed) if (!current.has(track)) {
            track.removeEventListener("cuechange",schedule);
            subscribed.delete(track);
        }
        for (const track of current) if (!subscribed.has(track)) {
            track.addEventListener("cuechange",schedule);
            subscribed.add(track);
        }
        schedule();
    }
    for (const event of ["change","addtrack","removetrack"]) video.textTracks.addEventListener(event,syncTracks);
    syncTracks();
    return () => {
        observer.disconnect();
        for (const event of ["change","addtrack","removetrack"]) video.textTracks.removeEventListener(event,syncTracks);
        for (const track of subscribed) track.removeEventListener("cuechange",schedule);
        video.removeAttribute("data-silune-pip-cues");
        document.adoptedStyleSheets = document.adoptedStyleSheets.filter(s => s !== cueStyle);
        cancelAnimationFrame(scheduled);
        overlay.remove();
        root.adoptedStyleSheets = root.adoptedStyleSheets.filter(s => s !== sheet);
    };
};
