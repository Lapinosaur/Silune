declare const SILUNE_EDGE_X: number;
declare const SILUNE_EDGE_Y: number;

(() => {
    const x = SILUNE_EDGE_X * innerWidth;
    const y = SILUNE_EDGE_Y * innerHeight;
    let node = document.elementFromPoint(x, y);
    while (node?.shadowRoot) {
        const inner = node.shadowRoot.elementFromPoint(x, y);
        if (!inner || inner === node) break;
        node = inner;
    }
    while (node) {
        if (node.matches("a[href],button,input,select,textarea,summary,label,iframe,video,audio,[tabindex],[onclick],[role=button],[role=link],[role=menuitem],[role=tab],[role=slider]") ||
            (node instanceof HTMLElement && node.isContentEditable) ||
            getComputedStyle(node).cursor === "pointer") return true;
        const root = node.getRootNode();
        node = node.parentElement ?? (root instanceof ShadowRoot ? root.host : null);
    }
    return false;
})();
