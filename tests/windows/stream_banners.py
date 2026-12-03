"""Check KAA's banner columns and fixed toolbar in the Shield fixture."""


def check_stream_banners(page, enabled):
    page.evaluate("""() => {
        document.body.insertAdjacentHTML('afterbegin', `<div id="app">
          <div id="premium-swipey-bar" style="height:44px">Promotion</div>
          <header id="main-app-bar" style="height: 64px; margin-top:44px">Navigation</header>
          <main class="v-main" style="padding:108px 0 0 16px">
            <div class="player-container"><button>Play</button><div id="ad-player-cover">Ad</div></div>
            <div class="col-12" id="ad-only"><div class="text-center rs"><div class="hide-button">Hide</div></div></div>
            <div class="col-12" id="episodes"><div class="text-center rs"><div class="hide-button">Hide</div></div>
            <a href="#episode">Episode 1</a></div></main></div>`);
    }""")
    for selector in ["#premium-swipey-bar", "#ad-only", "#episodes .rs", "#ad-player-cover"]:
        assert page.locator(selector).is_visible() != enabled, selector
    assert page.get_by_text("Episode 1", exact=True).is_visible()
    assert page.get_by_role("button", name="Play", exact=True).is_visible()
    toolbar = page.locator("#main-app-bar")
    main = page.locator("#app main")
    assert toolbar.evaluate("e => getComputedStyle(e).marginTop") == ("0px" if enabled else "44px")
    assert main.evaluate("e => getComputedStyle(e).paddingLeft") == "16px"
    for height in [64, 56]:
        toolbar.evaluate("(e,height) => e.style.height = height + 'px'", height)
        assert main.evaluate("e => getComputedStyle(e).paddingTop") == (f"{height}px" if enabled else "108px")
