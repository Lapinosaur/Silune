(() => {
    BROWSER_TOOLTIP_WIDGET(document);
    const sections = Array.from(document.querySelectorAll("section"));
    const back = document.querySelector<HTMLButtonElement>("#back")!;
    const next = document.querySelector<HTMLButtonElement>("#next")!;
    const skip = document.querySelector<HTMLButtonElement>("#skip")!;
    const progress = document.querySelector<HTMLElement>("#progress")!;
    const choices = Array.from(document.querySelectorAll<HTMLButtonElement>(".choice"));
    function showLayout(layout: string) {
        for (const choice of choices) {
            choice.setAttribute("aria-pressed", String(choice.dataset.action === layout));
        }
    }
    showLayout(document.querySelector("main")!.dataset.layout!);
    window.addEventListener("silune-layout", event => showLayout((event as CustomEvent<string>).detail));
    window.addEventListener("silune-import", event => {
        document.querySelector("#import-status")!.textContent = (event as CustomEvent<string>).detail;
    });
    let step = 0;

    function showStep() {
        const last = step === sections.length - 1;
        sections.forEach((section, index) => { section.hidden = index !== step; });
        back.hidden = step === 0;
        skip.hidden = last;
        next.dataset.icon = last ? "check" : "next";
        next.textContent = last ? "Finish" : "Continue";
        progress.textContent = `${step + 1} of ${sections.length}`;
        const heading = sections[step]!.querySelector("h1")!;
        heading.tabIndex = -1;
        heading.focus();
        if (sections[step].contains(choices[0])) activate("layout-state");
    }

    function activate(action: string) {
        window.open("about:blank", "WELCOME_TOKEN" + action);
    }

    for (const option of document.querySelectorAll<HTMLInputElement>('input[name="assistant"]')) {
        option.addEventListener("change", () => { if (option.checked) activate("assistant-" + option.value); });
    }

    const arc = document.querySelector<HTMLButtonElement>("#arc")!;
    const arcStatus = document.querySelector<HTMLElement>("#arc-status")!;
    const arcDescription = document.querySelector("#arc-description")!;
    const applyDescription = arcDescription.textContent;
    function showArc(action: string, message: string) {
        arcDescription.textContent = action === "Undo" ? "Restore the settings changed by this preset." : applyDescription;
        arc.disabled = action === "Set up";
        arc.dataset.icon = action === "Undo" ? "undo" : "layout";
        arc.textContent = action === "Undo" ? "Undo Arc setup" : "Set up like Arc";
        arc.onclick = () => activate(action === "Undo" ? "arc-undo" : "arc-apply");
        arcStatus.textContent = message;
    }
    showArc(arc.dataset.initial!, "");
    window.addEventListener("silune-arc", event => {
        const { action, message } = (event as CustomEvent<{action: string; message: string}>).detail;
        showArc(action, message);
    });

    back.onclick = () => { step--; showStep(); };
    next.onclick = () => {
        if (step === sections.length - 1) activate("finish");
        else { step++; showStep(); }
    };
    for (const button of document.querySelectorAll<HTMLButtonElement>("[data-action]")) {
        button.onclick = () => activate(button.dataset.action!);
    }
    showStep();
})();
