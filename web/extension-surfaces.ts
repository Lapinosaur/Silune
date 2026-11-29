// Discover only pages published by this installed extension.
(async () => {
    const api = globalThis.chrome;
    const manifest: ExtensionManifest = api?.runtime?.getManifest?.() ||
        JSON.parse(document.querySelector("pre")?.textContent ?? document.body.textContent);
    let popup: string | undefined | null = (manifest.action ?? manifest.browser_action)?.default_popup;
    try {
        const selected = await api?.action?.getPopup?.({});
        if (typeof selected === "string") {
            const url = selected && new URL(selected, location.href);
            popup = url && url.protocol === location.protocol && url.host === location.host
                ? url.pathname + url.search + url.hash : null;
        }
    } catch { /* Older runtimes provide the action declared in the manifest. */ }
    const permitted = manifest.permissions?.includes("sidePanel");
    let panel = permitted ? manifest.side_panel?.default_path : null;
    let actionPanel = false;
    try {
        const settings = permitted ? await api?.sidePanel?.getOptions({}) : undefined;
        if (settings?.enabled === false) panel = null;
        else if (settings?.path) panel = settings.path;
    } catch { /* Some runtimes expose only the manifest default. */ }
    try { actionPanel = Boolean((await api?.sidePanel?.getPanelBehavior())?.openPanelOnActionClick); } catch {}
    const options = manifest.options_ui?.page || manifest.options_page;
    return {popup, panel, actionPanel, options};
})()
