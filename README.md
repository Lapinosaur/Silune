# Silune

Silune is a lightweight Windows browser by Lapinosaur. Keep work and personal tabs in separate Spaces, hover over a tab for a Glance preview, or open two pages side by side in Split View.

**[Download Silune for Windows x64](https://github.com/Lapinosaur/Silune/releases/latest/download/Silune.exe)**

[View release notes and SHA-256 checksums](https://github.com/Lapinosaur/Silune/releases/latest)

![Silune with a page open and its tabs arranged in the sidebar](docs/images/browser.png)

## First launch

Open `Silune.exe` on Windows 11 x64. You can skip the welcome screen. Silune follows the Windows theme, shows loading progress on each tab and respects your reduced-motion preference. Press **Ctrl+L** to enter an address or search. Press **Ctrl+,** to open Settings. If Windows asks for the browser runtime, install [Microsoft Edge WebView2 Evergreen](https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section).

## Make it yours

In **Settings > Appearance**, choose a glass style, adjust the spacing of controls and decide where the sidebar sits. Press **Ctrl+B** to collapse or expand the sidebar. In a web editor, **Ctrl+B** keeps its editing function. Open Bookmarks with **Ctrl+Shift+O**. Silune includes English and supports optional compressed language packs for Settings.

Choose your side-panel assistant on the welcome screen or in **Settings > Browsing > Default assistant**. ChatGPT is selected on a new installation. Choose **No assistant** to open Bookmarks in the panel.

![Silune Appearance settings showing glass style, transparency and control spacing](docs/images/appearance.png)

## Video player

Right-click a video and choose **Play in Silune**, or type **>Play in Silune** in the address bar. With VLC 3 for Windows x64 installed, Silune can play direct, same-origin MP4 and WebM clips up to 16 MiB in a native window. Use **Use site player** or press **Escape** to resume in the page. Play, pause, mute and 15-second seeking are available by keyboard.

The browser uses VLC from its standard installation folder. For a portable installation, set `SILUNE_VLC_DIRECTORY` to its absolute directory before launching Silune. Private windows, live streams, protected or signed-in media, and sites with active subtitle tracks keep their website player. Media is fetched through the browser without credentials.

## Updates

Silune checks for stable releases hourly while you browse. It downloads a new version in the background, verifies its published SHA-256 checksum and installs it the next time you open Silune from its shortcut. To restart sooner, click the update icon beside Reload in the navigation controls, or press **F6** and then **Enter**. If the new browser fails to start, Silune restores the previous version. In **Settings > About**, turn off **Automatic app updates** to review the release notes and choose **Install** for each version. **Check for releases hourly** and update notices have separate switches.

## Project

- [Build and test Silune](docs/development.md)
- [Publish a release](docs/publishing.md)
- [MIT license](LICENSE)
- [Third-party notices](licenses/)

The interface is inspired by [Search by Office Commun](https://github.com/driceroland/Search).
