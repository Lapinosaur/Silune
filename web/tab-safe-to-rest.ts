((): boolean => {
    // Run inside each document. No form values or media details leave its origin.
    const doc = document;
    const view = window;
    try {
        if (doc.readyState !== "complete") return false;
        if (view !== view.top && (view.origin === "null" || doc.URL === "about:blank")) return false;
        const key: unique symbol = Symbol.for("silune.captureInUse");
        const capturing = (view as typeof window & { [key]?: () => boolean })[key];
        if ((view !== view.top && view.navigator.mediaDevices && !capturing) || capturing?.()) return false;
        if (doc.pictureInPictureElement || doc.fullscreenElement || doc.querySelector("object,embed")) return false;
        for (const player of doc.querySelectorAll<HTMLMediaElement>("audio,video")) {
            if ((!player.paused && !player.ended) || (view.MediaStream && player.srcObject instanceof view.MediaStream && player.srcObject.active)) return false;
        }
        for (const field of doc.querySelectorAll<HTMLElement>("input,textarea,select,[contenteditable]")) {
            if (field.isContentEditable) {
                if (field.textContent?.trim()) return false;
            } else if (field instanceof view.HTMLSelectElement) {
                const options = Array.from(field.options);
                if (field.multiple) {
                    if (options.some(option => option.selected !== option.defaultSelected)) return false;
                } else {
                    // A single-select uses its last explicit default, or the first enabled
                    // option when it is a dropdown with no explicit default.
                    let initial = -1;
                    options.forEach((option, i) => { if (option.defaultSelected) initial = i; });
                    if (initial < 0 && field.size <= 1) initial = options.findIndex(option => !option.matches(":disabled"));
                    if (field.selectedIndex !== initial) return false;
                }
            } else if (field instanceof view.HTMLInputElement && (field.type === "checkbox" || field.type === "radio")) {
                if (field.checked !== field.defaultChecked) return false;
            } else if (field instanceof view.HTMLInputElement || field instanceof view.HTMLTextAreaElement) {
                if (field.value !== field.defaultValue) return false;
            }
        }
        return true;
    } catch {
        return false;
    }
})();
