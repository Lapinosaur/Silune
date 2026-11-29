// Expose a toolbar-only click action through WebView2's native page menu.
// Chromium grants activeTab when the user selects this item.
(() => {
    const manifest = chrome.runtime.getManifest();
    type Listener = (tab: BrowserTab) => void;
    const listeners = new Set<Listener>();
    const menu = "aeris.invokeAction";
    const action = chrome.action || (chrome.action = {});
    Object.defineProperty(action, "onClicked", {value: {
        addListener: (listener: Listener) => listeners.add(listener),
        removeListener: (listener: Listener) => listeners.delete(listener),
        hasListener: (listener: Listener) => listeners.has(listener),
        hasListeners: () => listeners.size > 0
    }});
    chrome.runtime.onInstalled.addListener(() => {
        chrome.contextMenus.create({id: menu, title: manifest.action?.default_title || manifest.name, contexts: ["page"], documentUrlPatterns: ["http://*/*", "https://*/*"]});
    });
    chrome.contextMenus.onClicked.addListener((info, tab) => {
        if (info.menuItemId === menu) for (const listener of listeners) listener(tab);
    });
})();
