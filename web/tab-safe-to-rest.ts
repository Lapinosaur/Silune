((): boolean => {
    if (document.pictureInPictureElement || document.fullscreenElement || document.querySelector("iframe,object,embed")) {
        return false;
    }
    for (const player of document.querySelectorAll<HTMLMediaElement>("audio,video")) {
        if ((!player.paused && !player.ended) || (player.srcObject instanceof MediaStream && player.srcObject.active)) return false;
    }
    for (const field of document.querySelectorAll<HTMLElement>("input,textarea,select,[contenteditable]")) {
        if (field.isContentEditable) {
            if (field.textContent?.trim()) return false;
        } else if (field instanceof HTMLSelectElement) {
            if (Array.from(field.options).some(option => option.selected !== option.defaultSelected)) return false;
        } else if (field instanceof HTMLInputElement && (field.type === "checkbox" || field.type === "radio")) {
            if (field.checked !== field.defaultChecked) return false;
        } else if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
            if (field.value !== field.defaultValue) return false;
        }
    }
    return true;
})();
