interface TranslationState {
    abort: AbortController;
    edits: Map<Text, { original: string; translated: string }>;
    session?: LocalTranslator;
}
(async () => {
    const requested = TARGET_LANGUAGE;
    const rules = SOURCE_RULES;
    if (rules) {
        const lang = document.documentElement.lang.toLowerCase();
        if (
            !lang ||
            !rules.some((code) => lang === code.toLowerCase() || lang.startsWith(code.toLowerCase() + '-'))
        )
            return {};
    }
    const target = requested || navigator.language || 'en';
    const stateKey = '__searchPageTranslation';
    const previous = globalThis[stateKey];
    if (previous) {
        if (rules) return {};
        previous.abort.abort();
        previous.session?.destroy();
        let restored = 0;
        for (const [node, data] of previous.edits) {
            if (node.isConnected && node.data === data.translated) {
                node.data = data.original;
                restored++;
            }
        }
        delete globalThis[stateKey];
        return { message: 'Original page restored.', restored };
    }
    if (!isSecureContext || typeof Translator !== 'function')
        return { message: 'On-device translation is unavailable for this page or runtime.' };
    const state: TranslationState = (globalThis[stateKey] = {
        abort: new AbortController(),
        edits: new Map<Text, { original: string; translated: string }>(),
    });
    try {
        let from = document.documentElement.lang.trim();
        if (!from && typeof LanguageDetector === 'function') {
            const detector = await LanguageDetector.create({ signal: state.abort.signal });
            try {
                from = (await detector.detect((document.body?.innerText || '').slice(0, 2048)))[0]
                    ?.detectedLanguage;
            } finally {
                detector.destroy();
            }
        }
        if (!from) throw Error('The page language could not be identified.');
        const code = (s: string) => new Intl.Locale(s).language;
        if (code(from) === code(target)) throw Error('The page already uses the selected language.');
        const options = { sourceLanguage: from, targetLanguage: target };
        const availability = await Translator.availability(options);
        if (rules && availability !== 'available') {
            delete globalThis[stateKey];
            return {};
        }
        if (availability === 'unavailable')
            throw Error('No local translation model is available for this language pair.');
        state.session = await Translator.create({ ...options, signal: state.abort.signal });
        const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
        const nodes = [];
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
            const parent = node.parentElement;
            if (
                !(node instanceof Text) ||
                !node.data.trim() ||
                !parent ||
                parent.closest(
                    'script,style,noscript,template,code,pre,kbd,samp,textarea,input,select,option,[contenteditable]:not([contenteditable="false"]),[translate=no],[hidden],[aria-hidden=true]',
                )
            )
                continue;
            if (!parent.getClientRects().length) continue;
            nodes.push(node);
        }
        for (const node of nodes) {
            const original = node.data;
            if (!node.isConnected || !original.trim()) continue;
            const translated = await state.session.translate(original.trim(), { signal: state.abort.signal });
            if (!node.isConnected || node.data !== original) continue;
            const value = original.replace(original.trim(), () => translated);
            state.edits.set(node, { original, translated: value });
            node.data = value;
        }
        const count = state.edits.size;
        if (!count) {
            delete globalThis[stateKey];
            return { message: 'No readable page text was found.' };
        }
        return { message: 'Page translated. Choose Translate page again to restore the original.', count };
    } catch (error) {
        if (globalThis[stateKey] === state && !state.edits.size) delete globalThis[stateKey];
        return {
            message:
                error.name === 'AbortError'
                    ? 'Translation cancelled.'
                    : error.message || 'Local translation failed.',
        };
    } finally {
        state.session?.destroy();
        state.session = null;
    }
})();
