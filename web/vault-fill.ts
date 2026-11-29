function fillSavedSignIn([origin, username, password]: [string, string, string]): boolean {
    if (window.top !== window || location.origin !== origin || !window.isSecureContext) return false;
    const visible = (field: HTMLInputElement) =>
        !field.disabled && !field.readOnly && field.getClientRects().length > 0;
    const candidates = Array.from(document.querySelectorAll<HTMLInputElement>('input[type=password]')).filter(
        (field) => visible(field) && field.autocomplete !== 'new-password',
    );
    const field =
        document.activeElement instanceof HTMLInputElement && candidates.includes(document.activeElement)
            ? document.activeElement
            : candidates.length === 1
              ? candidates[0]
              : null;
    if (!field || !field.form || new URL(field.form.action || location.href, location.href).origin !== origin)
        return false;
    const inputs = Array.from(field.form.elements).filter(
        (el): el is HTMLInputElement => el instanceof HTMLInputElement && visible(el),
    );
    const account =
        inputs.find((el) => el.autocomplete === 'username') ||
        inputs
            .slice(0, inputs.indexOf(field))
            .reverse()
            .find((el) => ['email', 'text'].includes(el.type));
    if (account) account.value = username;
    field.value = password;
    for (const el of [account, field]) if (el) el.dispatchEvent(new Event('input', { bubbles: true }));
    return true;
}
