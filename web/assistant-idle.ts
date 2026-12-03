(() => {
    // A visible, ready composer is positive evidence. Unknown UIs stay awake.
    const visible = (node: Element) => node.getClientRects().length > 0 &&
        getComputedStyle(node).visibility !== "hidden";
    const busy = '[aria-busy="true"],[data-is-streaming="true"],[data-testid*="stop" i],button[aria-label*="stop" i],button[aria-label*="cancel response" i],button[title*="stop generating" i],button[aria-label*="interrupt" i]';
    if (Array.from(document.querySelectorAll(busy)).some(visible)) return false;
    const ready = '[data-testid="send-button"],[data-testid="composer-speech-button"],button[aria-label*="send" i],button[aria-label*="voice" i],button[title*="send" i],button[aria-label*="microphone" i]';
    return Array.from(document.querySelectorAll(ready)).some(visible) &&
        Array.from(document.querySelectorAll('textarea,[contenteditable="true"]')).some(visible);
})();
