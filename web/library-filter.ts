(() => {
    const input = document.querySelector("input")!;
    input.oninput = () => {
        const query = input.value.toLowerCase();
        for (const link of document.links) {
            link.hidden = !(link.textContent ?? "").toLowerCase().includes(query);
        }
    };
})();
