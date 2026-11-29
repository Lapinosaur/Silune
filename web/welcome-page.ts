(() => {
    const sections = Array.from(document.querySelectorAll("section"));
    const back = document.querySelector<HTMLButtonElement>("#back")!;
    const next = document.querySelector<HTMLButtonElement>("#next")!;
    const skip = document.querySelector<HTMLButtonElement>("#skip")!;
    const progress = document.querySelector<HTMLElement>("#progress")!;
    let step = 0;

    function showStep() {
        const last = step === sections.length - 1;
        sections.forEach((section, index) => { section.hidden = index !== step; });
        back.hidden = step === 0;
        skip.hidden = last;
        next.textContent = last ? "Finish" : "Continue";
        progress.textContent = `${step + 1} of ${sections.length}`;
        const heading = sections[step]!.querySelector("h1")!;
        heading.tabIndex = -1;
        heading.focus();
    }

    function activate(action: string) {
        window.open("about:blank", "WELCOME_TOKEN" + action);
    }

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
