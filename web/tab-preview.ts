declare const SILUNE_FETCH_PREVIEW: boolean;

(async () => {
    const meta = (names: string[], limit: number) => {
        for (const name of names) {
            const tag = document.querySelector<HTMLMetaElement>(
                'meta[property="' + name + '" i],meta[name="' + name + '" i]'
            );
            const value = tag?.content.trim().replace(/\s+/g, " ");
            if (value) return value.slice(0, limit);
        }
        return "";
    };
    const title = meta(["og:title", "twitter:title"], 240);
    const description = meta(["og:description", "description", "twitter:description"], 400);
    const data = { title, description, image: "" };
    const declared = meta(["og:image:secure_url", "og:image", "twitter:image"], 4096);
    if (!declared) return data;
    let decoded: ImageBitmap | undefined;
    try {
        const url = new URL(declared, document.baseURI);
        if (!["https:", "http:"].includes(url.protocol) || url.username || url.password) return data;
        const displayed = Array.from(document.images).find(img =>
            img.complete && img.naturalWidth && img.currentSrc === url.href);
        if (!displayed && (!SILUNE_FETCH_PREVIEW || url.origin !== location.origin)) return data;
        if (!displayed) {
            const controller = new AbortController();
            const timer = setTimeout(() => controller.abort(), 1800);
            try {
                const response = await fetch(url, {credentials: "omit", mode: "same-origin", redirect: "error",
                    referrerPolicy: "no-referrer", signal: controller.signal});
                if (!response.ok || !/^image\/(jpeg|png|webp|avif)(;|$)/i.test(response.headers.get("Content-Type") || "")) return data;
                const reader = response.body?.getReader();
                if (!reader) return data;
                const chunks: Uint8Array<ArrayBuffer>[] = [];
                let length = 0;
                for (;;) {
                    const part = await reader.read();
                    if (part.done) break;
                    length += part.value.byteLength;
                    if (length > 3_000_000) { await reader.cancel(); return data; }
                    chunks.push(new Uint8Array(part.value));
                }
                decoded = await createImageBitmap(new Blob(chunks), {resizeWidth: 480, resizeQuality: "high"});
            } finally { clearTimeout(timer); }
        }
        const source = displayed || decoded;
        const sw = displayed ? displayed.naturalWidth : decoded.width;
        const sh = displayed ? displayed.naturalHeight : decoded.height;
        const canvas = document.createElement("canvas");
        canvas.width = 480;
        canvas.height = 298;
        const ctx = canvas.getContext("2d");
        if (!ctx || !sw || !sh) return data;
        const ratio = Math.max(canvas.width / sw, canvas.height / sh);
        ctx.drawImage(source, (canvas.width-sw*ratio)/2, (canvas.height-sh*ratio)/2, sw*ratio, sh*ratio);
        data.image = canvas.toDataURL("image/jpeg", 0.74);
    } catch { /* Cross-origin and unavailable artwork fall back to the page thumbnail. */ }
    finally { decoded?.close(); }
    return data;
})();
