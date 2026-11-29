(() => {
    const labels = {
        pause: "Pause", resume: "Resume", cancel: "Cancel", dismiss: "Dismiss",
        reveal: "Show in folder", remove: "Remove from list", capture: "Show in folder",
    };
    interface Download {
        id: number | string;
        name: string;
        received: number | null;
        total?: number | null;
        status: string;
        actions: (keyof typeof labels)[];
    }
    const bridge = window as Window & {
        aerisDownloadsKey?: string;
        aerisUpdateDownloads?: (rows: Download[]) => void;
    };
    const list = document.querySelector("section")!;
    const search = document.querySelector("input")!;
    const empty = document.querySelector("p")!;
    bridge.aerisDownloadsKey = "DOCUMENT_KEY";
    let rows: Download[] = [];
    let previous = "";

    function formatSize(bytes: number): string {
        const divisor = bytes < 1024 ? 1 : bytes < 1048576 ? 1024 : 1048576;
        const unit = divisor === 1 ? "byte" : divisor === 1024 ? "kilobyte" : "megabyte";
        return new Intl.NumberFormat(undefined, {
            style: "unit", unit, unitDisplay: "short", maximumFractionDigits: 1,
        }).format(bytes / divisor);
    }

    function draw() {
        const focus = document.activeElement instanceof HTMLElement ? document.activeElement.dataset.action : undefined;
        list.replaceChildren();
        const query = search.value.toLowerCase();
        for (const row of rows.filter(row => row.name.toLowerCase().includes(query))) {
            const item = document.createElement("article");
            const name = document.createElement("strong");
            const status = document.createElement("small");
            name.textContent = row.name;
            status.textContent = row.received === null ? row.status : `${row.status} · ${formatSize(row.received)}`;
            item.append(name, status);
            if (row.status === "Downloading" || row.status === "Paused") {
                const bar = document.createElement("progress");
                bar.setAttribute("aria-label", "Download progress");
                if (row.total != null && row.total > 0) {
                    bar.max = row.total;
                    bar.value = row.received ?? 0;
                }
                item.append(bar);
            }
            for (const action of row.actions) {
                const button = document.createElement("button");
                const command = action + "-" + row.id;
                button.textContent = labels[action];
                button.dataset.action = command;
                button.onclick = () => window.open("about:blank", "aeris-download-" + bridge.aerisDownloadsKey + "-" + command);
                item.append(button);
            }
            list.append(item);
        }
        if (focus) {
            const button = Array.from(list.querySelectorAll("button")).find(button => button.dataset.action === focus);
            button?.focus({preventScroll: true});
        }
        empty.hidden = list.childElementCount > 0;
        empty.textContent = query ? "No matching downloads." : "No downloads yet.";
    }
    search.oninput = draw;
    bridge.aerisUpdateDownloads = value => {
        const key = JSON.stringify(value);
        if (key === previous) return;
        previous = key;
        rows = value;
        draw();
    };
})();
