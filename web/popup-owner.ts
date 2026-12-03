declare const POPUP_URL: string;
declare const OWNER_WINDOW: number;
(() => {
    if (window.top !== window || location.href !== POPUP_URL) return;
    type Filter = { active?: boolean; currentWindow?: boolean; lastFocusedWindow?: boolean; windowId?: number };
    type TabAPI = { query(criteria: Filter, ...args: unknown[]): unknown };
    type Namespace = { tabs?: TabAPI };
    const extensions = globalThis as typeof globalThis & { chrome?: Namespace; browser?: Namespace };
    for (const tabs of new Set([extensions.chrome?.tabs, extensions.browser?.tabs])) {
        if (typeof tabs?.query !== "function") continue;
        const query = tabs.query.bind(tabs);
        tabs.query = (criteria, ...args) => {
            if (criteria?.active === true && criteria.currentWindow === true &&
                criteria.windowId === undefined && criteria.lastFocusedWindow === undefined) {
                const {currentWindow: _, ...filter} = criteria;
                return query({...filter, windowId: OWNER_WINDOW}, ...args);
            }
            return query(criteria, ...args);
        };
    }
})();
