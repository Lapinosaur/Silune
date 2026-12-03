(() => {
    let sheet: CSSStyleSheet;
    return (value: string | undefined, name: string, change?: (shown: boolean) => void) => {
        const host = document.createElement('span');
        host.dataset.siluneSpoiler = '';
        const root = host.attachShadow({mode:'open'});
        const button = document.createElement('button');
        button.type = 'button';
        const label = document.createElement('span');
        const overlay = document.createElement('span');
        overlay.className = 'overlay';
        overlay.setAttribute('aria-hidden', 'true');
        const eye = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
        eye.setAttribute('viewBox', '0 0 24 24');
        const path = document.createElementNS(eye.namespaceURI, 'path');
        path.setAttribute('d', 'M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12ZM15 12a3 3 0 1 0-6 0 3 3 0 0 0 6 0Z');
        eye.append(path);
        overlay.append(eye);
        button.append(label, overlay);
        if (!sheet) {
            sheet = new CSSStyleSheet();
            sheet.replaceSync(SILUNE_SPOILER_STYLE);
        }
        root.adoptedStyleSheets = [sheet];
        root.append(button);
        let revealed = false;
        function render(show: boolean) {
            revealed = show;
            label.textContent = show ? (value ?? 'Hide') : '••••••';
            button.setAttribute('aria-pressed', String(show));
            button.setAttribute('aria-label', show ? 'Hide ' + name + (value ? ', ' + value : '') : 'Show ' + name);
        }
        render(false);
        button.addEventListener('click', event => {
            event.preventDefault();
            event.stopPropagation();
            if (change) change(!revealed);
            else render(!revealed);
        });
        return {host, render};
    };
})()
