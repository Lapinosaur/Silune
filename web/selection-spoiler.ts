(() => {
    if (!document.hasFocus() || document.activeElement instanceof HTMLIFrameElement) return;
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || !selection.rangeCount) return;
    const range = selection.getRangeAt(0);
    const container = range.commonAncestorContainer;
    const root = container.getRootNode();
    if (root instanceof ShadowRoot && root.host.hasAttribute('data-silune-spoiler')) return;
    const skip = 'script,style,noscript,textarea,input,select,option,[data-silune-spoiler]';
    const segments: {node: Text; start: number; end: number}[] = [];
    function collect(node: Text) {
        const parent = node.parentElement;
        if (!parent || parent.closest(skip) || (parent as HTMLElement).isContentEditable) return;
        const start = node === range.startContainer ? range.startOffset : 0;
        const end = node === range.endContainer ? range.endOffset : node.length;
        if (node.data.slice(start, end).trim()) segments.push({node,start,end});
    }
    if (container instanceof Text) collect(container);
    else {
        const walk = document.createTreeWalker(container, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
            acceptNode(node) {
                if (!range.intersectsNode(node) || (node instanceof Element && node.matches(skip))) return NodeFilter.FILTER_REJECT;
                return node instanceof Text ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP;
            }
        });
        while (walk.nextNode()) collect(walk.currentNode as Text);
    }
    if (!segments.length) return;
    selection.removeAllRanges();
    const parts: {host: HTMLElement; original: Text; render(shown: boolean): void}[] = [];
    function setShown(show: boolean) { for (const part of parts) part.render(show); }
    for (const {node, start, end} of segments) {
        if (end < node.length) node.splitText(end);
        const original = start ? node.splitText(start) : node;
        const spoiler = SILUNE_SPOILER(original.data, 'selected text', setShown);
        original.replaceWith(spoiler.host);
        parts.push({...spoiler, original});
    }
    // Restore the document before it can enter the back/forward cache.
    // The document need not retain a removed selection until the next navigation.
    const group = new WeakRef(parts);
    window.addEventListener('pagehide', () => {
        for (const part of group.deref() ?? []) part.host.replaceWith(part.original);
    }, {once:true});
})();
