(async () => {
    const link = document.querySelector<HTMLLinkElement>('link[rel~="search" i][type="application/opensearchdescription+xml" i][href]');
    if (!link || location.protocol !== 'https:' || location.pathname !== '/') return;
    const description = new URL(link.href);
    if (description.origin !== location.origin) return;
    const response = await fetch(description, {
        credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer',
        cache: 'no-store', signal: AbortSignal.timeout(5000)
    });
    if (!response.ok || !response.body) return;
    const reader = response.body.getReader(), decoder = new TextDecoder();
    let text = '', size = 0;
    for (;;) {
        const {value, done} = await reader.read();
        if (done) break;
        size += value.byteLength;
        if (size > 65536) { await reader.cancel(); return; }
        text += decoder.decode(value, {stream:true});
    }
    text += decoder.decode();
    if (/<!DOCTYPE/i.test(text)) return;
    const xml = new DOMParser().parseFromString(text, 'application/xml');
    if (xml.documentElement.localName !== 'OpenSearchDescription') return;
    for (const node of xml.getElementsByTagNameNS('*', 'Url')) {
        if (node.getAttribute('type') !== 'text/html' || (node.getAttribute('method') || 'GET').toUpperCase() !== 'GET') continue;
        const raw = (node.getAttribute('template') || '').replaceAll('{searchTerms}', '%s').replace(/\{[^{}]*\?\}/g, '');
        if (/[{}]/.test(raw) || raw.split('%s').length !== 2) continue;
        if (new URL(raw.replace('%s', 'query')).origin === location.origin) return raw;
    }
})().catch(() => null)
