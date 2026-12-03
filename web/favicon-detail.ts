declare const SILUNE_ICON_URI: string;
declare const SILUNE_ICON_MIN: number;

(async () => {
    if (!/^https?:$/.test(location.protocol)) return null;
    const target = 96;
    const options = new Map<string, number>();
    function offer(href: string, rank: number) {
        const url = new URL(href, document.baseURI);
        if (url.origin !== location.origin || url.username || url.password || !/^https?:$/.test(url.protocol)) return;
        const prior = options.get(url.href);
        if (prior === undefined || rank < prior) options.set(url.href, rank);
    }
    for (const link of Array.from(document.querySelectorAll<HTMLLinkElement>("link[rel][href]")).slice(0, 128)) {
        const regular = link.relList.contains("icon");
        if (!regular && !link.relList.contains("apple-touch-icon")) continue;
        if (link.media && !matchMedia(link.media).matches) continue;
        const scalable = link.type === "image/svg+xml" || link.sizes.contains("any") || /\.svg(?:$|[?#])/i.test(link.href);
        const sizes = Array.from(link.sizes).map(size => /^(\d+)x\1$/i.exec(size)).filter(Boolean).map(match => Number(match[1]));
        const size = sizes.filter(n => n >= target).sort((a,b) => a-b)[0] || Math.max(0,...sizes);
        if (!scalable && size && size <= SILUNE_ICON_MIN) continue;
        // Prefer an ordinary scalable icon, then the nearest adequate raster. Touch art is last.
        const rank = scalable ? 0 : size >= target ? 1 + (size-target)/65536 : size ? 2 + (target-size)/target : 4;
        offer(link.href, (regular ? 0 : 8) + rank);
    }
    if (SILUNE_ICON_URI) offer(SILUNE_ICON_URI, 5);
    for (const [url] of [...options].sort((a,b) => a[1]-b[1]).slice(0,3)) {
        let objectUrl = "";
        let bitmap: ImageBitmap | undefined;
        try {
            const response = await fetch(url, {mode:"same-origin", credentials:"omit", redirect:"error", cache:"force-cache", referrerPolicy:"no-referrer", signal:AbortSignal.timeout(2500)});
            const limit = 512 * 1024;
            if (!response.ok || !response.body || Number(response.headers.get("content-length")) > limit) continue;
            const reader = response.body.getReader(), chunks: ArrayBuffer[] = [];
            let length = 0;
            for (;;) {
                const {done, value} = await reader.read();
                if (done) break;
                length += value.length;
                if (length > limit) { await reader.cancel(); break; }
                chunks.push(value.slice().buffer);
            }
            if (!length || length > limit) continue;
            const blob = new Blob(chunks, {type:response.headers.get("content-type")?.split(";")[0] || ""});
            let source: CanvasImageSource, width: number, height: number;
            if (blob.type === "image/svg+xml") {
                const img = new Image();
                objectUrl = URL.createObjectURL(blob);
                img.src = objectUrl;
                await img.decode();
                source = img;
                width = img.naturalWidth;
                height = img.naturalHeight;
                // Vector paths remain crisp when painted at the destination resolution.
                const factor = target / Math.max(width,height);
                width *= factor;
                height *= factor;
            } else {
                bitmap = await createImageBitmap(blob);
                source = bitmap; width = bitmap.width; height = bitmap.height;
            }
            if (Math.min(width,height) <= SILUNE_ICON_MIN || !Number.isFinite(width + height)) continue;
            const factor = Math.min(1, target / Math.max(width,height));
            const canvas = document.createElement("canvas");
            canvas.width = Math.max(1, Math.round(width*factor));
            canvas.height = Math.max(1, Math.round(height*factor));
            const ctx = canvas.getContext("2d");
            if (!ctx) continue;
            ctx.imageSmoothingQuality = "high";
            ctx.drawImage(source, 0,0,canvas.width,canvas.height);
            return canvas.toDataURL("image/png");
        } catch {
            // Keep the engine's icon when the site, decoder or content policy rejects a candidate.
        } finally {
            bitmap?.close();
            if (objectUrl) URL.revokeObjectURL(objectUrl);
        }
    }
    return null;
})()
