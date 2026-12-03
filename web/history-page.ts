(() => {
    BROWSER_TOOLTIP_WIDGET(document);
    type Tuple = [string, string, string, number | null, boolean];
    type Row = {id:string; url:string; title:string; origin:string; path:string; count:number | null; earlier:boolean};
    const element = <T extends HTMLElement>(id: string) => document.getElementById("history-" + id) as T;
    const list = element("list"), search = element<HTMLInputElement>("search"), all = element<HTMLInputElement>("all");
    const remove = element<HTMLButtonElement>("remove"), clear = element<HTMLButtonElement>("clear");
    const more = element<HTMLButtonElement>("more"), dialog = element<HTMLDialogElement>("confirm");
    const token = document.body.dataset.token!;
    let rows: Row[] = [], incoming: Row[] = [], filtered: Row[] = [], limit = 100;
    const selection = new Map<string,string>();
    const totals = new Map<string,{count:number;earlier:boolean}>();
    let paths: Record<string,string> = {}, icons = new Map<string,string>(), originIcons = new Map<string,string>();
    let proposed: [string,string][] = [], approved: [string,string][] = [];
    let anchor = "";
    const count = (n:number, unit:string) => n.toLocaleString() + " " + unit + (n === 1 ? "" : "s");
    function controls() {
        const checked = filtered.filter(r => selection.get(r.id) === r.url).length;
        all.checked = !!filtered.length && checked === filtered.length;
        all.indeterminate = checked > 0 && checked < filtered.length;
        all.disabled = !filtered.length;
        remove.hidden = clear.hidden = !selection.size;
        element("select-label").textContent = search.value.trim() ? "Select matching" : "Select all";
        element("selection").textContent = selection.size ? selection.size.toLocaleString() + " selected" : count(filtered.length, "page");
    }
    function updateChecks() {
        for (const box of list.querySelectorAll<HTMLInputElement>("input[type=checkbox]")) {
            box.checked = selection.has(box.value);
        }
        controls();
    }
    function selectRow(row: Row, checked: boolean, extend: boolean) {
        const here = filtered.indexOf(row), start = filtered.findIndex(r => r.id === anchor);
        const range = extend && start >= 0 ? filtered.slice(Math.min(start,here),Math.max(start,here)+1) : [row];
        for (const item of range) {
            if (checked) selection.set(item.id,item.url); else selection.delete(item.id);
        }
        anchor = row.id;
        updateChecks();
    }
    function confirmRemoval(target: [string,string][]) {
        if (!target.length) return;
        proposed = target;
        if (archived) {
            element("question").textContent = "Remove " + count(target.length,"archived tab") + "?";
            element("scope").textContent = "These tabs will no longer be available to reopen from this profile’s archive.";
            dialog.showModal();
            return;
        }
        element("question").textContent = "Delete " + count(target.length,"page") + " from history?";
        const matched = new Set(filtered.map(r => r.id));
        const outside = target.filter(([id]) => !matched.has(id)).length;
        element("scope").textContent = "This removes the recorded visits for " +
            (target.length===1 ? target[0][1] : "these pages") + " from this profile." +
            (outside ? " " + count(outside,"selected page") + " outside the current filter." : "");
        dialog.showModal();
    }
    function label(tag:string, text:string) {
        const node = document.createElement(tag);
        node.textContent = text;
        return node;
    }
    type Archived = [string,string,string,number];
    let archive: Archived[] = [];
    let archived = false;
    function renderArchive() {
        const terms = search.value.toLowerCase().trim().split(/\s+/);
        const matches = archive.filter(([,url,title,closed]) => closed >= Math.floor(Date.now()/1000)-2592000 && terms.every(term => (url+" "+title).toLowerCase().includes(term)));
        const fragment = document.createDocumentFragment();
        for (const [id,url,title,closed] of matches) {
            const row = document.createElement("article");
            row.className = "archive-row";
            const info = document.createElement("div");
            info.append(label("strong",title || url),label("small",url));
            const date = new Date(closed*1000);
            const time = label("time",date.toLocaleDateString());
            time.setAttribute("datetime",date.toISOString());
            const open = document.createElement("button");
            open.type="button"; open.textContent="Reopen"; open.setAttribute("aria-label","Reopen "+(title || url));
            open.onclick=()=>window.open("about:blank","silune-archive-restore-"+token+"-"+id);
            const del = document.createElement("button");
            del.type = "button";
            del.dataset.icon = "trash";
            del.dataset.intent = "danger";
            del.dataset.tip = "Remove from archive";
            del.setAttribute("aria-label", "Remove " + (title || url));
            del.onclick = () => confirmRemoval([["archive:" + id,url]]);
            row.append(info,time,open,del);
            fragment.append(row);
        }
        if (!matches.length) fragment.append(label("p",search.value.trim() ? "No archived tabs match your search." : "No archived tabs."));
        element("archive-list").replaceChildren(fragment);
        element("clear-archive").hidden = !archive.length;
    }
    element("clear-archive").onclick = () => confirmRemoval(archive.map(([id,url]) => ["archive:" + id,url]));
    function switchView(showArchive:boolean) {
        archived=showArchive; search.value="";
        element("notice").textContent = "";
        search.placeholder=showArchive ? "Search archived tabs" : "Search history";
        search.setAttribute("aria-label",search.placeholder);
        element("archive-view").hidden=!showArchive;
        element("visits-view").hidden=showArchive;
        element("archive").setAttribute("aria-pressed",String(showArchive));
        element("visits").setAttribute("aria-pressed",String(!showArchive));
        render();
    }
    element("archive").onclick=()=>switchView(true);
    element("visits").onclick=()=>switchView(false);
    function render() {
        if (archived) {renderArchive();return;}
        const query = search.value.trim().toLowerCase();
        filtered = rows.filter(r => !query || (r.title+" "+r.url).toLowerCase().includes(query));
        const fragment = document.createDocumentFragment();
        for (const row of filtered.slice(0,limit)) {
            const item = document.createElement("article");
            item.className = "history-row";
            const box = document.createElement("input");
            box.type = "checkbox"; box.className = "choice-mark"; box.value = row.id; box.checked = selection.has(row.id);
            box.setAttribute("aria-label","Select " + (row.title || row.url));
            box.onclick = event => selectRow(row,box.checked,event.shiftKey);
            const icon = label("span",new URL(row.url).hostname.slice(0,1).toUpperCase());
            icon.className = "history-icon"; icon.setAttribute("aria-hidden","true");
            const image = icons.get(paths[row.path] || originIcons.get(row.origin));
            if (image) {
                const img = document.createElement("img"); img.alt = ""; img.src = image;
                img.onerror = () => { icon.textContent = new URL(row.url).hostname.slice(0,1).toUpperCase(); };
                icon.replaceChildren(img);
            }
            const link = document.createElement("a");
            link.href = row.url;
            link.append(label("strong",row.title || row.url), label("small",row.url.replace(/^https?:\/\//i, "")));
            const site = totals.get(row.origin)!;
            const pageVisits = row.count === null ? "Page visits unknown" : count(row.count,"page visit");
            const siteVisits = !site.count && site.earlier ? "Site visits unknown" : count(site.count,"site visit");
            const summary = row.count === null && !site.count ? "Earlier visit totals are unknown" :
                pageVisits + " · " + siteVisits + (site.earlier ? " · Earlier site total unknown" : "");
            const details = label("span",summary);
            details.className = "visits"; details.dataset.tip = "Site totals for " + row.origin;
            const del = document.createElement("button"); del.type="button"; del.dataset.icon="trash"; del.dataset.intent="danger"; del.dataset.tip="Delete from history";
            del.setAttribute("aria-label","Delete " + (row.title || row.url));
            del.onclick=()=>confirmRemoval([[row.id,row.url]]);
            item.onclick=event=>{
                if (!(event.target as Element).closest("a,button,input")) selectRow(row,!selection.has(row.id),event.shiftKey);
            };
            item.append(box,icon,link,details,del); fragment.append(item);
        }
        const focused = document.activeElement;
        const oldRow = list.contains(focused) ? focused.closest<HTMLElement>(".history-row") : null;
        const oldRowId = oldRow?.querySelector("input")?.value;
        const oldIndex = oldRow ? Array.prototype.indexOf.call(list.children, oldRow) : -1;
        list.replaceChildren(fragment);
        if (oldRowId) {
            const box = list.querySelector<HTMLInputElement>('input[value="' + CSS.escape(oldRowId) + '"]');
            const next = box?.parentElement || list.children[Math.min(oldIndex,list.childElementCount-1)];
            const control = next?.querySelector<HTMLElement>(focused.localName);
            (control || search).focus({preventScroll:true});
        }
        const empty=element("empty"); empty.hidden=!!filtered.length;
        empty.textContent=query ? "No pages match your search." : "No history yet.";
        more.hidden=filtered.length<=limit;
        controls();
    }
    const receive = (key:string, mode:string, payload:unknown) => {
        if (key !== token) return;
        if (mode === "start") {
            incoming=[]; paths=payload as Record<string,string>; icons=new Map(); originIcons=new Map();
            for (const [path,hash] of Object.entries(paths)) {
                try {
                    const origin=new URL(path).origin;
                    if (!originIcons.has(origin)) originIcons.set(origin,hash);
                    else if (originIcons.get(origin)!==hash) originIcons.set(origin,"");
                } catch {}
            }
        } else if (mode === "icon") {
            const [id,data]=payload as [string,string]; icons.set(id,data);
        } else if (mode === "rows") {
            for (const [id,raw,title,visits,earlier] of payload as Tuple[]) {
                try {
                    const url=new URL(raw); if (!["http:","https:"].includes(url.protocol)) continue;
                    incoming.push({id,url:raw,title,origin:url.origin,path:url.origin+url.pathname,count:visits,earlier});
                } catch {}
            }
        } else if (mode === "archive") {
            archive=payload as Archived[];
        } else if (mode === "end") {
            rows=incoming; totals.clear();
            const current=new Map(rows.map(row=>[row.id,row.url]));
            for (const [id,url] of selection) if (current.get(id)!==url) selection.delete(id);
            for (const row of rows) {
                const site=totals.get(row.origin)||{count:0,earlier:false};
                site.count+=row.count||0; site.earlier ||= row.earlier || row.count===null; totals.set(row.origin,site);
            }
            render();
        }
    };
    const take = (key:string) => {const result=key===token ? approved : []; approved=[]; return result;};
    const removed = (key:string,n:number) => {if (key===token) element("notice").textContent=count(n,archived ? "archived tab" : "page")+" deleted.";};
    const show = (archive:boolean) => {
        if (archived === archive) return;
        if (dialog.open) dialog.close();
        switchView(archive);
    };
    Object.assign(window,{siluneHistory:{receive,take,removed,show}});
    search.oninput=()=>{limit=100;render();};
    more.onclick=()=>{limit+=100;render();};
    all.onchange=()=>{
        for (const row of filtered) {if (all.checked) selection.set(row.id,row.url); else selection.delete(row.id);}
        updateChecks();
    };
    clear.onclick=()=>{selection.clear();updateChecks();(all.disabled ? search : all).focus();};
    remove.onclick=()=>confirmRemoval([...selection]);
    element("cancel").onclick=()=>dialog.close();
    element("accept").onclick=()=>{
        approved=proposed.slice(); dialog.close();
        window.open("about:blank","silune-history-remove-"+token);
    };
    document.addEventListener("keydown",event=>{
        if (archived || dialog.open || event.target===search) return;
        if (event.ctrlKey && event.key.toLowerCase()==="a") {
            event.preventDefault();
            for (const row of filtered) selection.set(row.id,row.url);
            updateChecks();
        } else if (event.key==="Delete" && selection.size) {
            event.preventDefault();confirmRemoval([...selection]);
        }
    });
})();
