((node: Element): string => {
    // Read stable, visible labels before prices or action text. Never sample form values.
    const normalize = (value: string) => {
        const text = value.trim().replace(/\s+/g, " ");
        return text.length && text.length <= 220 ? text : "";
    };
    const label = node.getAttribute("aria-label");
    if (label && normalize(label)) return "label:" + normalize(label);
    const heading = node.querySelector("h1,h2,h3,h4,h5,h6,[role=heading]");
    if (heading && normalize(heading.textContent)) return "heading:" + normalize(heading.textContent);
    // Be conservative with large containers, changing copy and unlabeled widgets.
    const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    const words: string[] = [];
    let size = 0;
    for (let item = walker.nextNode(); item; item = walker.nextNode()) {
        if (item.parentElement?.closest("script,style,textarea,[contenteditable]")) continue;
        const text = item.textContent.trim();
        if (text) words.push(text);
        if ((size += text.length) > 220) return "";
    }
    const text = normalize(words.join(" "));
    return text ? "text:" + text : "";
})
