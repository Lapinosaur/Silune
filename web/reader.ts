interface MarkdownCopy {
    text: string;
    url: string;
}
(async () => {
    const followReaderTheme = READER_THEME;
    const sheet = READER_SHEET;
    const existing = document.querySelector<HTMLDialogElement>('dialog[data-aeris-reader]');
    if (existing?.open) {
        existing.close();
        return 'closed';
    }
    const key = Symbol.for('aeris.reader.request');
    if (document[key]) {
        document[key].abort();
        delete document[key];
        return 'closed';
    }
    function present(article: HTMLElement, title: string, from: string, sheet: string) {
        const dialog = document.createElement('dialog');
        dialog.dataset.aerisReader = '';
        dialog.setAttribute('aria-label', 'Reading mode');
        Object.assign(dialog.style, {
            position: 'fixed',
            inset: '0',
            width: '100%',
            height: '100%',
            maxWidth: 'none',
            maxHeight: 'none',
            boxSizing: 'border-box',
            padding: '0',
            margin: '0',
            border: '0',
        });
        const surface = document.createElement('div');
        if (!followReaderTheme) surface.dataset.officeLook = 'light';
        const shadow = surface.attachShadow({ mode: 'open' });
        const css = new CSSStyleSheet();
        css.replaceSync(sheet);
        shadow.adoptedStyleSheets = [css];
        const close = document.createElement('button');
        close.className = 'reader-tool';
        close.dataset.icon = 'close';
        close.dataset.tip = 'Exit reading mode';
        close.setAttribute('aria-label','Exit reading mode');
        close.onclick = () => dialog.close();
        const heading = document.createElement('h1');
        heading.textContent = title;
        const source = document.createElement('p');
        source.className = 'office-from';
        source.textContent = from;
        for (const node of article.querySelectorAll('object,embed,link,meta,base,script,form')) node.remove();
        for (const node of article.querySelectorAll('*')) {
            for (const attr of [...node.attributes]) {
                if (/^on/i.test(attr.name) || attr.name === 'srcdoc') node.removeAttribute(attr.name);
            }
            if (node instanceof HTMLAnchorElement && !/^(?:https?|mailto):$/.test(node.protocol))
                node.removeAttribute('href');
        }
        article.id = 'office-reader';
        article.prepend(heading, source);
        if (followReaderTheme) {
            const look = document.createElement('select');
            look.className = 'reader-tool';
            look.dataset.tip = 'Reading appearance';
            look.setAttribute('aria-label', 'Reading appearance');
            for (const [value, label] of [
                ['system', 'System'],
                ['light', 'Light'],
                ['dark', 'Dark'],
            ])
                look.add(new Option(label, value));
            look.onchange = () => {
                if (look.value === 'system') delete surface.dataset.officeLook;
                else surface.dataset.officeLook = look.value;
            };
            shadow.append(look);
        }
        shadow.append(close, article);
        dialog.append(surface);
        document.body.append(dialog);
        const hints = new AbortController();
        BROWSER_TOOLTIP_WIDGET(shadow, hints.signal);
        dialog.addEventListener('close', () => { hints.abort(); dialog.remove(); }, { once: true });
        dialog.showModal();
        close.focus({ preventScroll: true });
    }
    // Markdown representations are fetched only for the current page's origin.
    async function markdownCopy(signal: AbortSignal): Promise<MarkdownCopy | null> {
        const types = ['text/markdown', 'text/x-markdown'];
        const mime = (value) => (value || '').split(';')[0].trim().toLowerCase();
        const maxBytes = 4_000_000;
        const own = mime(document.contentType);
        if (types.includes(own) || (own === 'text/plain' && /\.(md|markdown)$/i.test(location.pathname))) {
            const text = document.body?.textContent || '';
            return text.length <= maxBytes ? { text, url: location.href } : null;
        }
        if (!/^https?:$/.test(location.protocol)) return null;

        async function fetchCopy(url: URL | string, declared: boolean): Promise<MarkdownCopy | null> {
            const controller = new AbortController();
            const cancel = () => controller.abort();
            if (signal.aborted) return null;
            signal.addEventListener('abort', cancel, { once: true });
            const timer = setTimeout(cancel, declared ? 5000 : 1500);
            try {
                const response = await fetch(url, {
                    headers: { Accept: 'text/markdown, text/plain;q=0.5' },
                    credentials: 'same-origin',
                    mode: 'same-origin',
                    signal: controller.signal,
                    cache: 'no-store',
                });
                const kind = mime(response.headers.get('Content-Type'));
                if (
                    !response.ok ||
                    !response.body ||
                    !(types.includes(kind) || (declared && kind === 'text/plain')) ||
                    Number(response.headers.get('Content-Length')) > maxBytes
                )
                    return null;
                const reader = response.body.getReader();
                const decoder = new TextDecoder();
                let bytes = 0,
                    text = '';
                while (true) {
                    const { done, value } = await reader.read();
                    if (done) break;
                    bytes += value.length;
                    if (bytes > maxBytes) return null;
                    text += decoder.decode(value, { stream: true });
                }
                text += decoder.decode();
                return text.trim() && !/^\s*<(!doctype|html)/i.test(text)
                    ? { text, url: response.url }
                    : null;
            } catch {
                return null;
            } finally {
                clearTimeout(timer);
                controller.abort();
                signal.removeEventListener('abort', cancel);
            }
        }
        for (const link of document.querySelectorAll<HTMLLinkElement>('link[rel~="alternate" i][type]')) {
            if (!types.includes(mime(link.type))) continue;
            let url;
            try {
                url = new URL(link.href);
            } catch {
                continue;
            }
            if (url.origin !== location.origin) continue;
            const found = await fetchCopy(url.href, true);
            if (found || signal.aborted) return found;
            break;
        }
        const guess = new URL(location.href);
        if (/\.(md|markdown)$/i.test(guess.pathname)) return null;
        guess.hash = '';
        guess.pathname += guess.pathname.endsWith('/') ? 'index.html.md' : '.md';
        return fetchCopy(guess.href, false);
    }

    // The renderer builds a small set of DOM elements. Source HTML remains ordinary text.
    function markdownArticle(copy: MarkdownCopy) {
        const article = document.createElement('article');
        const lines = copy.text.replace(/^\uFEFF/, '').replace(/\r\n?/g, '\n').split('\n');
        let metadataTitle = '';
        if (lines[0]?.trim() === '---' && lines[1]?.includes(':')) {
            const end = lines.findIndex((line, i) => i > 0 && /^(---|\.\.\.)$/.test(line.trim()));
            if (end > 0) {
                const field = lines.slice(1, end).find(line => line.startsWith('title:'));
                metadataTitle = (field?.slice(6).trim() || '').replace(/^(["'])(.*)\1$/, '$2');
                lines.splice(0, end + 1);
            }
        }
        let container: HTMLElement = article;
        const callouts: {name: string; element: HTMLElement}[] = [];
        let title = '',
            paragraph = [],
            block = null,
            fence = '',
            list = null;
        function inline(parent: HTMLElement, text: string) {
            const pattern =
                /(!?)\[([^\]\n]*)\]\(([^()\s]+)\)|`([^`\n]+)`|\*\*([^*\n]+)\*\*|__([^_\n]+)__|\*([^*\n]+)\*|~~([^~\n]+)~~/g;
            let offset = 0;
            for (const m of text.matchAll(pattern)) {
                parent.append(text.slice(offset, m.index));
                offset = m.index + m[0].length;
                if (m[3]) {
                    let url;
                    try {
                        url = new URL(m[3], copy.url);
                    } catch {}
                    if (url && (/^https?:$/.test(url.protocol) || (!m[1] && url.protocol === 'mailto:'))) {
                        const element = document.createElement(m[1] ? 'img' : 'a');
                        if (element instanceof HTMLImageElement) {
                            element.src = url.href;
                            element.alt = m[2];
                        } else {
                            element.href = url.href;
                            element.textContent = m[2];
                        }
                        parent.append(element);
                    } else parent.append(m[2]);
                } else {
                    const el = document.createElement(m[4] ? 'code' : m[7] ? 'em' : m[8] ? 'del' : 'strong');
                    el.textContent = m[4] || m[5] || m[6] || m[7] || m[8];
                    parent.append(el);
                }
            }
            parent.append(text.slice(offset));
        }
        function flush() {
            if (paragraph.length) {
                const p = document.createElement('p');
                inline(p, paragraph.join(' '));
                container.append(p);
                paragraph = [];
            }
        }
        // Keep escaped pipes inside their cell. Delimiter alignment applies to every row.
        function cells(line: string): string[] {
            return line.trim().replace(/^\|/, '').replace(/(?<!\\)\|$/, '')
                .split(/(?<!\\)\|/).map(value => value.trim().replace(/\\\|/g, '|'));
        }
        function table(first: string[], alignment: string[], offset: number): number {
            const node = document.createElement('table');
            const head = node.createTHead(), body = node.createTBody();
            function row(group: HTMLTableSectionElement, values: string[], tag: 'th'|'td') {
                const tr = group.insertRow();
                for (let col = 0; col < alignment.length; col++) {
                    const cell = document.createElement(tag);
                    const pattern = alignment[col];
                    if (pattern.startsWith(':')) cell.style.textAlign = pattern.endsWith(':') ? 'center' : 'left';
                    else if (pattern.endsWith(':')) cell.style.textAlign = 'right';
                    inline(cell, values[col] || '');
                    tr.append(cell);
                }
            }
            row(head, first, 'th');
            while (offset + 1 < lines.length && lines[offset + 1].includes('|') && lines[offset + 1].trim()) {
                row(body, cells(lines[++offset]), 'td');
            }
            container.append(node);
            return offset;
        }
        for (let index = 0; index < lines.length; index++) {
            const line = lines[index];
            const marker = line.match(/^\s*(`{3,}|~{3,})(.*)$/);
            if (block) {
                if (
                    marker &&
                    marker[1][0] === fence[0] &&
                    marker[1].length >= fence.length &&
                    !marker[2].trim()
                )
                    block = null;
                else block.append(line + '\n');
                continue;
            }
            if (marker) {
                flush();
                list = null;
                const pre = document.createElement('pre');
                block = document.createElement('code');
                pre.append(block);
                container.append(pre);
                fence = marker[1];
                continue;
            }
            const component = line.trim().match(/^<(\/?)(Note|Tip|Info|Warning|Caution|Danger|Check|Callout|Aside|Admonition)(?:\s+[^<>]*)?>$/i);
            if (component) {
                flush();
                list = null;
                const name = component[2].toLowerCase();
                if (!component[1]) {
                    const quote = document.createElement('blockquote');
                    container.append(quote);
                    callouts.push({name, element: quote});
                    container = quote;
                } else if (callouts.at(-1)?.name === name) {
                    callouts.pop();
                    container = callouts.at(-1)?.element || article;
                }
                continue;
            }
            if (line.includes('|') && /^\s*[:|\-][\s:|\-]+$/.test(lines[index + 1] || '')) {
                const first = cells(line), alignment = cells(lines[index + 1]);
                if (first.length === alignment.length && alignment.every(cell => /^:?-+:?$/.test(cell))) {
                    flush();
                    list = null;
                    index = table(first, alignment, index + 1);
                    continue;
                }
            }
            const heading = line.match(/^(#{1,6})\s+(.+)$/),
                bullet = line.match(/^\s*([-*+]|\d+\.)\s+(.+)$/);
            if (heading) {
                flush();
                list = null;
                const h = document.createElement('h' + heading[1].length);
                inline(h, heading[2]);
                if (heading[1] === '#' && !title && container === article) title = h.textContent;
                else container.append(h);
            } else if (bullet) {
                flush();
                const tag = /\d/.test(bullet[1]) ? 'ol' : 'ul';
                if (list?.localName !== tag) {
                    list = document.createElement(tag);
                    container.append(list);
                }
                const li = document.createElement('li');
                const task = bullet[2].match(/^\[([ xX])\]\s+(.*)$/);
                if (task) {
                    const check = document.createElement('input');
                    check.type = 'checkbox';
                    check.disabled = true;
                    check.checked = task[1].toLowerCase() === 'x';
                    li.append(check, ' ');
                }
                inline(li, task ? task[2] : bullet[2]);
                list.append(li);
            } else if (!line.trim()) {
                flush();
                list = null;
            } else {
                list = null;
                paragraph.push(line.trim());
            }
        }
        flush();
        return { article, title: title || metadataTitle || document.querySelector('h1')?.textContent || document.title };
    }

    function extractDocument() {
        // Adapted from Search, Sources/Search/Reader.swift (MIT).
        // Keep reader-only image sources and layout hints off the live document.
        const readerAttributes = new WeakMap<Element, Map<string, string>>();
        function rememberAttribute(node: Element, name: string, value: string | number) {
            if (!readerAttributes.has(node)) readerAttributes.set(node, new Map());
            readerAttributes.get(node).set(name, String(value));
        }
        function readingCopy<T extends Node>(node: T): T {
            const clone = node.cloneNode(true) as T;
            if (!(node instanceof Element) || !(clone instanceof Element)) return clone;
            const originals = [node, ...node.querySelectorAll('*')];
            const copies = [clone, ...clone.querySelectorAll('*')];
            originals.forEach((item, index) => {
                for (const [name, value] of readerAttributes.get(item) || [])
                    copies[index].setAttribute(name, value);
            });
            return clone;
        }

        function prose(el: Element) {
            var paragraphs = el.querySelectorAll('p');
            if (paragraphs.length < 2) return 0;
            var letters = 0;
            for (var i = 0; i < paragraphs.length; i++) {
                letters += (paragraphs[i].innerText || '').length;
            }
            if (letters < 400) return 0;
            // A rail of related links has plenty of text and nothing to read.
            // What tells such a rail from an article is not how many links it
            // holds but how much of it they are: a rail is almost all link, an
            // article that cites its sources a tenth of itself at most. Counting
            // them punished every article with citations, by 14 apiece, until a
            // stray box of four link-free paragraphs outscored the article it sat
            // beside (#757). The ratio is taken from textContent, which asks for
            // no layout, and both halves of it are measured the same way.
            var whole = (el.textContent || '').length;
            if (!whole) return 0;
            var inside = 0,
                links = el.querySelectorAll('a');
            for (var j = 0; j < links.length; j++) {
                inside += (links[j].textContent || '').length;
            }
            return letters * (1 - Math.min(inside / whole, 1));
        }

        function best() {
            var candidates = document.querySelectorAll(
                'article, main, [role="main"], .post, .entry, .article, .content, #content, div, section',
            );
            var top = null,
                mark = 0;
            for (var i = 0; i < candidates.length; i++) {
                var el = candidates[i],
                    score = prose(el);
                if (!score) continue;
                if (!top) {
                    top = el;
                    mark = score;
                    continue;
                }
                // Between a box and one it holds, the smaller is taken unless the
                // larger is clearly better, not merely bigger. The box around an
                // article and its comments scores a little above the article, a
                // dozen short comments being text too, and reading mode would
                // bring the comments in. The two sit within a sixth of each other
                // there; a quarter is the margin, and any box further ahead than
                // that is a better one rather than a wider one.
                if (top.contains(el)) {
                    if (score * 1.25 > mark) {
                        top = el;
                        mark = score;
                    }
                } else if (el.contains(top)) {
                    if (score > mark * 1.25) {
                        top = el;
                        mark = score;
                    }
                } else if (score > mark) {
                    top = el;
                    mark = score;
                }
            }
            return top;
        }

        // Already an article: going back can bring one as it was left.

        var article = best();
        if (!article) return 'none';

        // The photo an article opens with isn't always in it: the FT keeps its
        // own in a topper beside the <article>. So the first large picture
        // before the text comes too, looked for no more than four boxes out,
        // and never in a menu, a rail or a footer.
        var lead = null;
        for (
            var up = article.parentElement, depth = 0;
            up && up !== document.body && depth < 4 && !lead;
            up = up.parentElement, depth++
        ) {
            var shown = up.querySelectorAll('figure, picture');
            for (var l = 0; l < shown.length && !lead; l++) {
                var face = shown[l].querySelector('img');
                // Before the text, and not around it.
                if (
                    face &&
                    article.compareDocumentPosition(shown[l]) === Node.DOCUMENT_POSITION_PRECEDING &&
                    !shown[l].closest('nav, aside, footer, [role="banner"]') &&
                    face.getBoundingClientRect().width >= 400
                )
                    lead = shown[l];
            }
        }

        // A chart's frame is as tall as its own script made it, and that script
        // won't run in the reader: the height is read while the page shows it.
        var framed = article.querySelectorAll('iframe');
        for (var z = 0; z < framed.length; z++) {
            rememberAttribute(
                framed[z],
                'data-office-height',
                Math.round(framed[z].getBoundingClientRect().height),
            );
        }

        // Bloomberg keeps an article's byline, its takeaways and the video it
        // opens with between the headline and the text, outside the part with
        // the most prose. Such parts of its head come along, in the page's
        // order: those drawn on the page, and never one from a menu, a rail or
        // a footer. Class names are matched in part and whatever their case,
        // as sites build them (BasicByline_byline__VTyoS); a subheading is an
        // h2.
        // The size a drawing in the text is given, an icon as often as not,
        // goes with the page's styles: left to itself, an <svg> fills the
        // column. The size it is drawn at is written onto it.
        var drawings = article.querySelectorAll('svg');
        for (var dr = 0; dr < drawings.length; dr++) {
            if (drawings[dr].parentElement.closest('svg')) continue;
            var drawn = drawings[dr].getBoundingClientRect();
            rememberAttribute(drawings[dr], 'width', Math.round(drawn.width));
            rememberAttribute(drawings[dr], 'height', Math.round(drawn.height));
        }

        var heading = document.querySelector('h1');
        var above = [];
        if (heading) {
            var found = document.querySelectorAll(
                '[class*="byline" i],[class*="takeaways" i],[class*="lede" i],h2',
            );
            for (var a = 0; a < found.length; a++) {
                var part = found[a];
                if (
                    part.contains(article) ||
                    article.contains(part) ||
                    above.some(function (o) {
                        return o.contains(part);
                    })
                )
                    continue;
                if (!(heading.compareDocumentPosition(part) & Node.DOCUMENT_POSITION_FOLLOWING)) continue;
                if (!(article.compareDocumentPosition(part) & Node.DOCUMENT_POSITION_PRECEDING)) continue;
                if (part.closest('nav, aside, footer, [role="banner"]') || !part.getClientRects().length)
                    continue;
                above.push(part);
            }
        }

        // Every picture is resolved while the real page is still standing.
        //
        // currentSrc is what the browser actually chose and loaded, after srcset,
        // sizes and <picture> have had their say. Reading it here and writing it
        // back as a plain src is the only way to be sure the reader shows the
        // same image the page did — copying the markup alone gets you a lazy
        // placeholder, or nothing at all.
        var late = [
            'data-src',
            'data-original',
            'data-lazy-src',
            'data-lazy',
            'data-full-src',
            'data-hi-res-src',
            'data-image',
            'data-echo',
        ];
        var pictures = Array.prototype.slice.call(article.querySelectorAll('img'));
        if (lead) pictures = pictures.concat(Array.prototype.slice.call(lead.querySelectorAll('img')));
        above.forEach(function (o) {
            pictures = pictures.concat(Array.prototype.slice.call(o.querySelectorAll('img')));
        });
        for (var i = 0; i < pictures.length; i++) {
            var picture = pictures[i];
            rememberAttribute(picture, 'loading', 'eager');
            var real = picture.currentSrc || picture.getAttribute('src') || '';
            // A one-pixel placeholder counts as nothing.
            if (!real || real.indexOf('data:image') === 0 || picture.naturalWidth <= 2) {
                for (var k = 0; k < late.length; k++) {
                    var kept = picture.getAttribute(late[k]);
                    if (kept) {
                        real = kept;
                        break;
                    }
                }
            }
            if (real) rememberAttribute(picture, 'src', real);
            var lateSet = picture.getAttribute('data-srcset');
            if (lateSet && !picture.getAttribute('srcset')) {
                rememberAttribute(picture, 'srcset', lateSet);
            }
        }

        // What the page's own styles hide, seen while they still apply: the
        // reading page goes without them (see present), and a label meant
        // only for screen readers, a menu folded shut or the mobile copy of a
        // table would all come into view. Pictures' sources and the like are
        // hidden by WebKit itself, which the reading page keeps.
        // Not a box that holds paragraphs, though: an article's folded-away
        // rest is still the article. The head's parts are looked at the same.
        var inherent = /^(SOURCE|TRACK|PARAM|AREA|TEMPLATE|BR|WBR|SCRIPT|STYLE|NOSCRIPT)$/;
        var all = [];
        [article].concat(above).forEach(function (root) {
            all = all.concat(Array.prototype.slice.call(root.querySelectorAll('*')));
        });
        for (var h = 0; h < all.length; h++) {
            var el = all[h];
            if (inherent.test(el.tagName) || el.closest('details:not([open])')) continue;
            var look = getComputedStyle(el);
            var gone = look.display === 'none' || look.visibility === 'hidden';
            if (!gone && (look.overflow === 'hidden' || look.clip !== 'auto')) {
                var box = el.getBoundingClientRect();
                // The usual way of hiding text from sight but not from a screen
                // reader: a box a pixel square, its overflow cut off.
                gone = box.width <= 1 && box.height <= 1;
            }
            if (gone && !(look.display === 'none' && el.querySelector('p')))
                rememberAttribute(el, 'data-office-hidden', '');
        }

        var title = (heading && heading.innerText.trim()) || document.title;

        var wrap = document.createElement('div');
        for (const child of article.childNodes) wrap.appendChild(readingCopy(child));
        for (var o = above.length - 1; o >= 0; o--) {
            var copy = readingCopy(above[o]);
            copy.classList.add('office-above');
            wrap.insertBefore(copy, wrap.firstChild);
        }

        var hidden = wrap.querySelectorAll('[data-office-hidden]');
        for (var d = 0; d < hidden.length; d++) hidden[d].remove();
        // A style written on an element is the page's styling too: a fixed
        // width, a white font for a dark box that isn't there any more.
        var styled = wrap.querySelectorAll('[style]');
        for (var y = 0; y < styled.length; y++) styled[y].removeAttribute('style');
        // The photo comes without the topper's own classes and styles, which
        // the page's stylesheet would still lay out as a topper: off to one
        // side, cropped.
        if (lead) {
            var opening = readingCopy(lead);
            var parts = [opening].concat(Array.prototype.slice.call(opening.querySelectorAll('*')));
            for (var x = 0; x < parts.length; x++) {
                parts[x].removeAttribute('class');
                parts[x].removeAttribute('style');
            }
            var after = wrap.firstChild;
            while (after instanceof Element && after.classList.contains('office-above'))
                after = after.nextSibling;
            wrap.insertBefore(opening, after);
        }

        // A picture in a button, a click to see it larger, is the picture:
        // Bloomberg puts every photo in one. The button goes and what it holds
        // stays.
        var pressed = wrap.querySelectorAll('button');
        for (var b = 0; b < pressed.length; b++) {
            if (!pressed[b].querySelector('img, picture, video')) continue;
            while (pressed[b].firstChild)
                pressed[b].parentNode.insertBefore(pressed[b].firstChild, pressed[b]);
            pressed[b].remove();
        }

        // What was arranged around the words rather than being part of them.
        // Not header: an article's opening image lives there as often as not.
        // A video.js player's controls, title bar and read-outs go too; the
        // video stays.
        var clutter = wrap.querySelectorAll(
            'script,style,noscript,form,nav,aside,footer,button,input,select,textarea,' +
                '[role="complementary"],[role="navigation"],[role="banner"],[aria-hidden="true"],' +
                '.video-js > [class*="vjs-"]:not(video)',
        );
        for (var c = 0; c < clutter.length; c++) clutter[c].remove();

        // So does a box inviting you to a newsletter, which Bloomberg sets in
        // the middle of the text. Only a short one: a newsletter's own page
        // may keep its whole text in a box named the same.
        var invites = wrap.querySelectorAll('[class*="newsletter" i]');
        for (var n = 0; n < invites.length; n++) {
            if (invites[n].querySelectorAll('p').length < 3) invites[n].remove();
        }

        // Embedded video is part of the article, and so is a chart or a map
        // from one of the chart makers a newsroom puts in it, at the height it
        // had. Any other frame is not: an advertisement, a widget.
        const players = ['youtube.com', 'youtube-nocookie.com', 'youtu.be', 'vimeo.com',
            'dailymotion.com', 'dai.ly', 'loom.com', 'streamable.com', 'wistia.com', 'wistia.net', 'ted.com'];
        const charts = ['flourish.studio', 'flo.uri.sh', 'datawrapper.de', 'dwcdn.net',
            'infogram.com', 'tableau.com', 'tableaupublic.com', 'ig.ft.com'];
        const belongsTo = (host: string, domains: string[]) =>
            domains.some(domain => host === domain || host.endsWith('.' + domain));
        for (const frame of wrap.querySelectorAll('iframe')) {
            const src = frame.getAttribute('src')?.trim();
            const address = (!src || /^about:blank(?:[?#]|$)/i.test(src)) ? frame.dataset.src : src;
            const url = address && URL.canParse(address, document.baseURI) ? new URL(address, document.baseURI) : null;
            if (!url || !['http:', 'https:'].includes(url.protocol) || url.username || url.password) {
                frame.remove();
                continue;
            }
            if (belongsTo(url.hostname, players)) {
                frame.removeAttribute('height');
                frame.removeAttribute('width');
            } else if (belongsTo(url.hostname, charts) ||
                       (belongsTo(url.hostname, ['google.com']) && /^\/maps(?:\/|$)/.test(url.pathname))) {
                const height = Number(frame.getAttribute('data-office-height'));
                frame.style.height = (height > 60 ? height : 420) + 'px';
                frame.className = 'office-chart';
            } else {
                frame.remove();
                continue;
            }
            frame.src = url.href;
        }

        // A video's poster, which its player also shows as a picture beside it:
        // once is enough.
        var videos = wrap.querySelectorAll('video'),
            posters = [];
        for (var v = 0; v < videos.length; v++) {
            if (videos[v].poster) posters.push(videos[v].poster);
        }
        var stills = wrap.querySelectorAll('img');
        for (var t = 0; t < stills.length; t++) {
            if (posters.indexOf(stills[t].src) >= 0 && !stills[t].closest('video')) stills[t].remove();
        }

        // A video its player fed from the page itself, through a blob: address,
        // has nothing to play once that player is gone. It plays from the plain
        // stream named beside it, using the browser's controls. Without a
        // usable stream, keep the poster if one is available.
        for (var q = 0; q < videos.length; q++) {
            var video = videos[q],
                fed = /^blob:/.test(video.getAttribute('src') || ''),
                plain = '';
            var named = video.querySelectorAll('source');
            for (var m = 0; m < named.length; m++) {
                if (/^blob:/.test(named[m].getAttribute('src') || '')) fed = true;
                else if (!plain && /^https?:/.test(named[m].src)) plain = named[m].src;
            }
            // For a recovered stream, expose its duration unless the publisher opted out.
            const loadMetadata = fed && plain && video.preload !== 'none';
            video.removeAttribute('autoplay');
            video.controls = true;
            video.preload = loadMetadata ? 'metadata' : 'none';
            if (!fed) continue;
            if (plain) {
                for (var r = 0; r < named.length; r++) named[r].remove();
                video.setAttribute('src', plain);
                video.setAttribute('playsinline', '');
                // Out of the player's box, which the page's stylesheet still sizes
                // for the player.
                var player = video.parentElement?.closest('.video-js');
                if (player) player.parentNode.replaceChild(video, player);
            } else if (video.poster) {
                var still = document.createElement('img');
                still.setAttribute('src', video.poster);
                video.parentNode.replaceChild(still, video);
            } else {
                video.remove();
            }
        }

        // A picture with nothing behind it is a broken icon, which is worse than
        // no picture at all.
        var keptImages = wrap.querySelectorAll('img');
        for (var g = 0; g < keptImages.length; g++) {
            var src = keptImages[g].getAttribute('src') || '';
            if (!src || src.indexOf('data:image') === 0) keptImages[g].remove();
        }

        // A box whose content went (the figure a frame sat in, the one a
        // picture with nothing behind it left) goes too, rather than stay as
        // an empty band.
        var boxes = wrap.querySelectorAll('figure, picture, div, section, p');
        for (var e = boxes.length - 1; e >= 0; e--) {
            if (
                !boxes[e].textContent.trim() &&
                !boxes[e].querySelector('img, video, audio, iframe, svg, canvas, table')
            )
                boxes[e].remove();
        }

        // The article's own heading goes when it only says the title again,
        // which the reader puts on top.
        var own = wrap.querySelector('h1');
        if (
            own &&
            own.textContent.replace(/\s+/g, ' ').trim().toLowerCase() ===
                title.replace(/\s+/g, ' ').toLowerCase()
        )
            own.remove();

        present(wrap, title, location.host.replace(/^www\./, ''), sheet);
        return 'read';
    }

    const pending = new AbortController();
    document[key] = pending;
    const original = location.href;
    try {
        const copy = await markdownCopy(pending.signal);
        if (pending.signal.aborted || location.href !== original) return 'closed';
        if (copy) {
            const { article, title } = markdownArticle(copy);
            present(article, title, location.host.replace(/^www\./, ''), sheet);
            return 'read';
        }
        return extractDocument();
    } finally {
        if (document[key] === pending) delete document[key];
    }
})();
