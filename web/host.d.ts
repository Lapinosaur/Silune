// Values substituted by the native host before evaluating a page script.
declare const SWIPE_TARGET: string;
declare const WAIT_FOR_CLICK: boolean;
declare const VIDEO_KEYS: boolean;
declare const PIN_MODE: number;
declare const PIN_KEEPS_SITE: boolean;
declare const PIN_SITE: string | null;
declare const AUTO_TRIGGER: boolean;
declare const AVAILABLE: boolean;
declare const ALLOW_SHAPES: boolean;
declare const CAN_UNDO: boolean;

interface BrowserTab { id?: number; url?: string }
interface ExtensionAction { default_title?: string; default_popup?: string }
interface ExtensionManifest {
    name: string;
    action?: ExtensionAction;
    browser_action?: ExtensionAction;
    permissions?: string[];
    side_panel?: { default_path?: string };
    options_ui?: { page?: string };
    options_page?: string;
}
declare var chrome: {
    webview?: {postMessage(value: unknown): void};
    runtime: {
        getManifest(): ExtensionManifest;
        onInstalled: { addListener(listener: () => void): void };
    };
    contextMenus: {
        create(item: {id: string; title: string; contexts: string[]; documentUrlPatterns: string[]}): void;
        onClicked: {addListener(listener: (info: {menuItemId: string | number}, tab: BrowserTab) => void): void};
    };
    action?: {getPopup?(details: object): Promise<string>};
    sidePanel?: {
        getOptions(details: object): Promise<{enabled?: boolean; path?: string}>;
        getPanelBehavior(): Promise<{openPanelOnActionClick?: boolean}>;
    };
};

declare const BROWSER_TOOLTIP_WIDGET: (root: Document | ShadowRoot, signal?: AbortSignal) => { dismiss(): void; toggle(control: HTMLElement): void };
declare const SILUNE_SPOILER_STYLE: string;
declare const SILUNE_SPOILER: (value: string | undefined, name: string, change?: (shown: boolean) => void) => {host: HTMLSpanElement; render(shown: boolean): void};
declare const BROWSER_KEYCAP_WIDGET: (root:ParentNode, action:(chord:string)=>void, signal:AbortSignal)=>void;
declare const BROWSER_KEYCAP_STYLE: string;
