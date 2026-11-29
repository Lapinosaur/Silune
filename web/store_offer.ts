// Reconcile the Store's own install slot. A native offer covers other markup.
(label: string, disabled: boolean, expected: string) => {
    if (
        window.top !== window ||
        location.protocol !== 'https:' ||
        !['chromewebstore.google.com', 'chrome.google.com'].includes(location.hostname) ||
        location.pathname.split('/').filter(Boolean).at(-1) !== expected
    )
        return false;
    const candidates = document.querySelectorAll('button');
    const visible = (el) => el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden';
    for (const original of candidates) {
        if (original.dataset.aerisStore || !visible(original)) continue;
        if (
            !/^Add to Chrome$/i.test(original.textContent.trim()) &&
            !(original.disabled && /chrome/i.test(original.textContent))
        )
            continue;
        const button = document.createElement('button');
        button.type = 'button';
        button.className = original.className;
        button.dataset.aerisStore = 'offer';
        button.addEventListener('click', (event) => {
            event.preventDefault();
            event.stopImmediatePropagation();
            if (event.isTrusted && !button.disabled) window.open('about:blank', 'aeris-store-add');
        });
        original.hidden = true;
        original.style.display = 'none';
        original.after(button);
    }
    let placed = false;
    for (const button of document.querySelectorAll<HTMLButtonElement>('button[data-aeris-store="offer"]')) {
        if (button.textContent !== label) button.textContent = label;
        button.disabled = disabled;
        if (visible(button)) placed = true;
    }
    return placed;
};
