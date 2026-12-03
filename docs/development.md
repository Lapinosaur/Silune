# Building Silune

On Windows, install Node.js with npm, Rust with the MSVC toolchain, the Visual Studio C++ desktop workload and the Windows SDK. From the repository root, run:

```powershell
.\build.ps1
```

The script installs the locked TypeScript compiler, runs the Rust tests and builds the release executable at `dist/Silune.exe`. It enforces the 10 MB executable budget. Node.js and TypeScript are build tools and are not distributed with the browser.

For incremental development, run `npm ci` once and use `cargo build --locked`. Cargo compiles the scripts in `web/` for WebView2 before embedding them. Windows integration tests and their fixtures live in `tests/windows/`. Release tooling and its tests are under `scripts/`.

On Windows, run `pythonw scripts/dev_watch.pyw` (Python 3.11 or later) for automatic development reloads. The launcher builds after source changes and reopens the browser after a successful build. Compilation errors are recorded in `dist/watch/build.log`. Closing the development browser stops the watcher.

For publishing, see the [release guide](publishing.md).

## Component styles

Place CSS for a Silune-owned control in `src/design_system/`. Load only the component styles used by that document or shadow root. Keep the page grid, breakpoints and placement in its integration. In TypeScript, pass runtime measurements, content and state to the component. Embedded controls on external websites must keep their existing document or shadow-root scope. Site filtering rules live with the blocker.

Native Windows controls use the palette in `native_bubbles`, the geometry and states in `components`, and the existing native button, menu, icon and preview renderers. Keep hit targets and paint bounds derived from the same geometry.

## Page controls

Use a single-select `<select>` for mutually exclusive choices in a dropdown. Native options provide type-ahead, keyboard selection and disabled states. Browser-owned pages and the reader load the shared page controls stylesheet. It defines the menu geometry, scrolling, focus and theme colours. Place visual previews inside their own clipping bounds so their radius can change independently of the menu and its rows.

Give icon buttons an accessible name. Use `data-tip` for a short hover or focus hint when it adds information. The shared tooltip handles positioning, dismissal and screen-reader descriptions. Connect it to the owning document or shadow root, including for controls added after the initial render.

Before introducing a local style, check the existing control sheets. When the same interaction or group of declarations occurs in three places, move it into the shared component and keep only the page-specific layout in the callers. Exercise long lists with the wheel and keyboard, check the popup near a viewport edge, and verify light, dark and Windows high-contrast colours.
