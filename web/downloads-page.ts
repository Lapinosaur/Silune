(() => {
    BROWSER_TOOLTIP_WIDGET(document);
    const labels = {
        pause: "Pause", resume: "Resume", cancel: "Cancel", dismiss: "Remove from list",
        reveal: "Show in File Explorer", remove: "Remove from list", forget: "Remove from list", capture: "Show in File Explorer",
        original: "Save original as…", stop: "Cancel encoding", redownload: "Download original again",
    };
    const icons: Record<keyof typeof labels, string> = {
        pause: "pause", resume: "resume", cancel: "close", dismiss: "trash", forget: "trash", reveal: "folder", remove: "trash", capture: "folder",
        original: "save", stop: "close", redownload: "download",
    };
    type Action = keyof typeof labels;
    interface Download {
        kind: "active" | "completed" | "canceled" | "capture";
        id: number | string;
        previousActive?: number | null;
        name: string;
        received: number | null;
        total?: number | null;
        status: string;
        actions: Action[];
        detail?: string;
        progress?: number | null;
    }
    type FormatSettings = {video: number; image: number; quality: number};
    const bridge = window as Window & {
        aerisDownloadsKey?: string;
        aerisUpdateDownloads?: (rows: Download[], settings?: FormatSettings) => void;
    };
    const list = document.getElementById("transfers")!;
    const search = document.querySelector<HTMLInputElement>("#download-search")!;
    const empty = document.getElementById("downloads-empty")!;
    const announcements = document.getElementById("transfer-announcements")!;
    const video = document.querySelector<HTMLSelectElement>("#video-format")!;
    const image = document.querySelector<HTMLSelectElement>("#image-format")!;
    function command(action: string) {
        window.open("about:blank", "aeris-download-" + bridge.aerisDownloadsKey + "-" + action);
    }
    const summary = document.getElementById("format-summary")!;
    const samples = new Map<string,string>();
    const preview = document.getElementById("output-formats") as HTMLDetailsElement;
    function updatePreview() {
        if (!preview.open) return;
        if (!samples.size) {
            const canvas = document.createElement("canvas");
            canvas.width = 160; canvas.height = 60;
            const ctx = canvas.getContext("2d")!;
            const sky = ctx.createLinearGradient(0,0,160,60);
            sky.addColorStop(0,"#ffd7a3"); sky.addColorStop(1,"#697fa9");
            ctx.fillStyle = sky; ctx.fillRect(0,0,160,60);
            ctx.fillStyle = "#fff1cf"; ctx.beginPath(); ctx.arc(119,20,9,0,Math.PI*2); ctx.fill();
            for (const [offset,color] of [[39,"#615671"],[50,"#343f57"]] as const) {
                ctx.fillStyle = color; ctx.beginPath(); ctx.moveTo(0,60);
                for (let x = 0; x <= 160; x++) ctx.lineTo(x,offset + Math.sin(x / 20 + offset) * 8);
                ctx.lineTo(160,60); ctx.fill();
            }
            [.98,.78,.54].forEach((q,i) => samples.set(String(i),canvas.toDataURL("image/jpeg",q)));
        }
        for (const [id,mode,label] of [["before","0","Original sample"],["after",image.value,"JPEG preview"]]) {
            const img = document.querySelector<HTMLImageElement>("#sample-"+id)!;
            const data = samples.get(mode)!;
            if (img.src === data) continue;
            img.src = data;
            img.nextElementSibling!.textContent = label + " · " + atob(data.split(",")[1]).length.toLocaleString("en") + " B";
        }
    }
    preview.ontoggle = updatePreview;
    function formatSummary() {
        updatePreview();
        const label = video.value === "0" && image.value === "0" ? "Keep originals" :
            video.selectedOptions[0].text + " video \u00b7 " + image.selectedOptions[0].text + " images";
        if (summary.textContent !== label) summary.textContent = label;
    }
    for (const [kind,select] of [["video",video],["image",image]] as const) {
        select.onchange = () => { formatSummary(); command(kind + "-" + select.value); };
    }
    document.getElementById("encoding-settings")!.onclick = () => command("settings-0");
    formatSummary();
    bridge.aerisDownloadsKey = "DOCUMENT_KEY";
    let rows: Download[] = [];
    let previous = "";

    const sizeFormatter = new Intl.NumberFormat("en", {maximumFractionDigits: 1});
    const units = ["bytes", "kB", "MB", "GB", "TB"];
    function formatSize(bytes: number): string {
        const index = bytes > 0 ? Math.min(units.length - 1, Math.floor(Math.log10(bytes) / 3)) : 0;
        return sizeFormatter.format(bytes / (1000 ** index)) + " " + (bytes === 1 ? "byte" : units[index]);
    }

    function makeDraggable(item: HTMLElement, row: Download) {
        item.classList.add("capture");
        item.dataset.tip = "Drag this screenshot onto a page";
        let origin: {x: number; y: number; pointer: number} | undefined;
        item.onpointerdown = event => {
            if (!event.isTrusted || event.button !== 0 || event.pointerType !== "mouse" ||
                (event.target instanceof Element && event.target.closest("button"))) return;
            event.preventDefault();
            item.setPointerCapture(event.pointerId);
            origin = {x: event.clientX, y: event.clientY, pointer: event.pointerId};
        };
        item.onlostpointercapture = () => { origin = undefined; };
        item.onpointermove = event => {
            if (!origin || event.pointerId !== origin.pointer || event.buttons !== 1 ||
                Math.hypot(event.clientX - origin.x, event.clientY - origin.y) < 5) return;
            origin = undefined;
            item.releasePointerCapture(event.pointerId);
            command("drag-" + row.id);
        };
    }

    function createRow(row: Download) {
        const item = document.createElement("article");
        const name = document.createElement("strong");
        const status = document.createElement("small");
        const bar = document.createElement("progress");
        const detail = document.createElement("span");
        detail.className = "transfer-detail";
        item.append(name,status,detail,bar);
        if (row.kind === "capture") makeDraggable(item,row);
        const actions = document.createElement("div");
        actions.className = "transfer-actions";
        item.append(actions);
        return {item,name,status,detail,bar,actions,signature:"",terminalStatus:"",
            returnAction:"reveal" as Action};
    }
    type RowView = ReturnType<typeof createRow>;
    function updateActions(view: RowView, row: Download) {
        const signature = JSON.stringify([row.id,row.name,row.status,row.actions]);
        if (view.signature === signature) return;
        view.signature = signature;
        if (row.status === "Saving original") view.returnAction = "original";
        if (row.status === "Downloading original") view.returnAction = "redownload";
        if (row.status === "Encoding") view.returnAction = "reveal";
        const buttons = Array.from(view.actions.querySelectorAll("button"));
        let index = 0;
        for (const action of row.actions) {
            if (!Object.hasOwn(labels,action)) continue;
            // Pause and Resume are two states of the same keyboard stop.
            const slot = action === "resume" ? "pause" : action;
            let button = buttons.find(b => b.dataset.slot === slot);
            if (!button) {
                button = document.createElement("button");
                button.type = "button";
                button.dataset.slot = slot;
                if (["cancel","dismiss","forget","remove","stop"].includes(action)) button.dataset.intent = "danger";
            }
            let label = labels[action];
            if (action === "stop" && row.status === "Saving original") label = "Cancel saving original";
            if (action === "stop" && row.status === "Downloading original") label = "Cancel downloading original";
            button.setAttribute("aria-label", label + " — " + row.name);
            button.dataset.icon = icons[action];
            button.dataset.tip = label;
            button.dataset.action = action + "-" + row.id;
            const next = view.actions.children.item(index++);
            if (button !== next) view.actions.insertBefore(button,next);
        }
        while (view.actions.children.length > index) view.actions.lastElementChild!.remove();
    }
    list.onclick = event => {
        const button = event.target instanceof Element && event.target.closest<HTMLButtonElement>("button[data-action]");
        if (button) command(button.dataset.action!);
    };
    function fileKind(name: string) {
        const extension = name.split(".").pop()?.toLowerCase() || "";
        if (["mp4","m4v","mkv","mov","webm","avi","wmv"].includes(extension)) return "video";
        if (["jpg","jpeg","png","avif","gif","webp","svg","heic","bmp","tif","tiff"].includes(extension)) return "image";
        if (["mp3","m4a","opus","ogg","flac","aac","wav"].includes(extension)) return "audio";
        if (["zip","7z","gz","rar","tar"].includes(extension)) return "archive";
        return "file";
    }
    // Keep a pressed or keyboard-focused button mounted while bytes arrive.
    const rendered = new Map<string,RowView>();
    function draw() {
        const query = search.value.toLowerCase();
        const visible = new Set<string>();
        const focused = document.activeElement instanceof HTMLButtonElement && list.contains(document.activeElement)
            ? document.activeElement : null;
        const focusedRow = focused?.closest("article");
        const focusedIndex = focusedRow ? Array.from(list.children).indexOf(focusedRow) : -1;
        let successor: HTMLButtonElement | null = null;
        const messages: string[] = [];
        let previousRow: Element | null = null;
        for (const row of rows) {
            if (!row.name.toLowerCase().includes(query)) continue;
            const key = row.kind + ":" + row.id;
            visible.add(key);
            const oldKey = "active:" + row.previousActive;
            const prior = row.previousActive != null ? rendered.get(oldKey) : undefined;
            if (prior) rendered.delete(oldKey);
            const existing = prior ?? rendered.get(key);
            const view = existing ?? createRow(row);
            rendered.set(key,view);
            const stopping = row.actions.includes("stop");
            const terminal = row.kind === "canceled" || (row.kind === "completed" && !stopping) ||
                (row.kind === "active" && row.actions.includes("dismiss"));
            if (existing && terminal && view.terminalStatus !== row.status) messages.push(row.name + ": " + row.status + ".");
            view.terminalStatus = terminal ? row.status : "";
            updateActions(view,row);
            if (focusedRow === view.item && focused) {
                const preferred = focused.dataset.slot === "stop" ? view.returnAction : "stop";
                if (stopping && (focused.dataset.slot === "original" || focused.dataset.slot === "redownload")) {
                    view.returnAction = focused.dataset.slot;
                }
                successor = view.item.contains(focused) ? focused :
                    view.actions.querySelector<HTMLButtonElement>(`button[data-slot="${preferred}"]`) ??
                    view.actions.querySelector("button");
            }
            if (view.name.textContent !== row.name) {
                view.name.textContent = row.name;
                view.item.dataset.kind = fileKind(row.name);
            }
            const bytes = row.received == null ? "" : formatSize(row.received);
            const fraction = row.status === "Downloading" || row.status === "Paused";
            const showTotal = fraction && row.total != null && row.total > 0;
            const activity = row.status === "Saving original" ? "Save" :
                row.status === "Downloading original" ? "Download" : "Encoding";
            const percent = Number.isFinite(row.progress) ? Math.max(0, Math.min(100,row.progress!)) :
                showTotal ? Math.max(0, Math.min(100,100 * (row.received ?? 0) / row.total!)) : undefined;
            const size = showTotal ? bytes + " of " + formatSize(row.total!) : bytes;
            const description = [row.status, size, percent == null ? "" : Math.floor(percent) + "%"].filter(Boolean).join(" \u00b7 ");
            if (view.status.textContent !== description) view.status.textContent = description;
            if (view.detail.textContent !== (row.detail || "")) view.detail.textContent = row.detail || "";
            view.detail.hidden = !row.detail;
            view.bar.hidden = !fraction && !stopping && row.progress == null;
            if (!view.bar.hidden) {
                view.bar.setAttribute("aria-label", (stopping ? activity : "Download") + " progress for " + row.name);
                view.bar.max = 100;
                if (percent != null) view.bar.value = percent;
                else if (row.status === "Paused") view.bar.value = 0;
                else view.bar.removeAttribute("value");
            }
            const next: Element | null = previousRow ? previousRow.nextElementSibling : list.firstElementChild;
            if (next !== view.item) list.insertBefore(view.item, next);
            previousRow = view.item;
        }
        for (const [key,view] of rendered) {
            if (!visible.has(key)) {
                view.item.remove();
                rendered.delete(key);
            }
        }
        if (focused && document.activeElement !== focused) {
            const adjacent = list.children.item(Math.min(focusedIndex,list.children.length - 1));
            (successor ?? adjacent?.querySelector("button") ?? search).focus();
        }
        if (messages.length) announcements.replaceChildren(document.createTextNode(messages.join(" ")));
        empty.hidden = list.childElementCount > 0;
        empty.textContent = query ? "No matching downloads." : "No downloads yet.";
    }
    search.oninput = draw;
    bridge.aerisUpdateDownloads = (value,settings) => {
        if (settings) {
            for (const [kind,select] of [["video",video],["image",image]] as const) {
                const index = settings[kind];
                if (select.selectedIndex !== index && Number.isInteger(index) && index >= 0 && index < select.length) {
                    select.selectedIndex = index;
                }
            }
            formatSummary();
        }
        const key = JSON.stringify(value);
        if (key === previous) return;
        previous = key;
        rows = value;
        draw();
    };
})();
