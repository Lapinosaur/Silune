// Values serialized by Rust when it injects each page script.
declare const DARKEN: boolean, FADE: boolean, ENABLED: boolean, AUTOMATIC: boolean;
declare const BACKSPACE: boolean, MIDDLE: boolean, ENABLE_PEEK: boolean, ALT_SPLIT: boolean;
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
