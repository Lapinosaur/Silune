// Some Chromium versions hide PublicKeyCredential but continue accepting publicKey options.
(() => {
    const container = navigator.credentials;
    if (!container) return;
    const prototype = Object.getPrototypeOf(container);
    for (const key of ["get", "create"]) {
        const descriptor = Object.getOwnPropertyDescriptor(prototype, key);
        if (!descriptor || typeof descriptor.value !== "function") continue;
        const original = descriptor.value;
        Object.defineProperty(prototype, key, { ...descriptor, value(options: CredentialRequestOptions | CredentialCreationOptions, ...rest: unknown[]) {
            if (options && options.publicKey != null) {
                return Promise.reject(new DOMException("Passkeys are disabled in Silune.", "NotAllowedError"));
            }
            return Reflect.apply(original, this, [options, ...rest]);
        }});
    }
})();
