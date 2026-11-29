(() => {
    const measure = document.querySelector<HTMLButtonElement>("#measure")!;
    const output = document.querySelector<HTMLElement>("#result")!;
    measure.onclick = () => {
        const start = performance.now();
        let last = start;
        const deltas: number[] = [];
        output.textContent = "Measuring… Scroll the page.";
        function frame(now: number) {
            if (now > last) deltas.push(now - last);
            last = now;
            if (now - start < 3000) {
                requestAnimationFrame(frame);
                return;
            }
            deltas.sort((a, b) => a - b);
            const median = deltas[Math.floor(deltas.length / 2)]!;
            const p95 = deltas[Math.floor(deltas.length * 0.95)]!;
            output.textContent = `${deltas.length} frames · median ${median.toFixed(1)} ms · p95 ${p95.toFixed(1)} ms. Measured on this page.`;
        }
        requestAnimationFrame(frame);
    };
})();
