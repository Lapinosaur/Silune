// Values serialized by Rust when it injects each page script.
declare const DARKEN: boolean, FADE: boolean, ENABLED: boolean, AUTOMATIC: boolean;
declare const BACKSPACE: boolean, MIDDLE: boolean, ENABLE_PEEK: boolean, ALT_SPLIT: boolean;
declare const PEEK_HIDDEN: boolean;
declare const PEEK_CAPTURE: boolean;
declare const TARGET_LANGUAGE: string | null, SOURCE_RULES: string[] | null;
declare const READER_THEME: boolean, READER_SHEET: string;
declare const TWIN_ARGUMENTS: [url: string, saved: TwinPosition | null];

interface Window {
    documentPictureInPicture?: EventTarget & {
        requestWindow(options?: { width?: number; height?: number }): Promise<Window>;
    };
    __officeDusk?: {
        update(config: DuskConfig): void;
        top(on: boolean): void;
        again(): void;
        force(on: boolean): void;
        state(): {
            native: boolean | undefined;
            shown: boolean;
            mode: string;
            kept: number;
            passes: number;
            ms: number;
            colours: unknown;
        };
    };
}

declare const DocumentPictureInPictureEvent: new (name: string, init: { window: Window }) => Event;
interface LocalTranslator {
    translate(text: string, options: { signal: AbortSignal }): Promise<string>;
    destroy(): void;
}
interface LanguagePair {
    sourceLanguage: string;
    targetLanguage: string;
}
declare const Translator: {
    availability(options: LanguagePair): Promise<string>;
    create(options: LanguagePair & { signal: AbortSignal }): Promise<LocalTranslator>;
    new (): never;
};
declare const LanguageDetector: {
    create(options: { signal: AbortSignal }): Promise<{
        detect(text: string): Promise<{ detectedLanguage: string }[]>;
        destroy(): void;
    }>;
    new (): never;
};

declare const BROWSER_HINT_STYLE: string;
declare const SILUNE_MOUNT_CAPTIONS: (video: HTMLVideoElement, host: HTMLElement) => () => void;
declare const SILUNE_PIP_STYLE: string;
declare const SILUNE_MOUNT_CONTROLS: (
    video: HTMLVideoElement,
    host: HTMLElement,
    send: (message: string) => void,
) => () => void;
declare const SILUNE_MOUNT_GEOMETRY: (video: HTMLVideoElement, send: (message: string) => void) => () => void;

declare const SILUNE_VIDEO_CSS: string;

declare const SILUNE_CAPTION_CSS: string;

declare const SILUNE_FRAME_CSS: string;

declare const SILUNE_VERIFICATION_CSS: string;
declare const SILUNE_RESIZE_CSS: string;
declare const BROWSER_SELECTION_STYLE: string;
