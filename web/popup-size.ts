((): [number, number] => {
    const body = document.body;
    const bounds = body.getBoundingClientRect();
    const style = getComputedStyle(body);
    const margin = (value: string): number => parseFloat(value) || 0;
    return [
        Math.max(bounds.width, body.scrollWidth) + margin(style.marginLeft) + margin(style.marginRight),
        Math.max(bounds.height, body.scrollHeight) + margin(style.marginTop) + margin(style.marginBottom),
    ];
})();
