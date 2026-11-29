# Building Silune

On Windows, install Node.js with npm, Rust with the MSVC toolchain, the Visual Studio C++ desktop workload and the Windows SDK. From the repository root, run:

```powershell
.\build.ps1
```

The script installs the locked TypeScript compiler, runs the Rust tests and builds the release executable at `dist/Silune.exe`. It enforces the 10 MB executable budget. Node.js and TypeScript are build tools and are not distributed with the browser.

For incremental development, run `npm ci` once and use `cargo build --locked`. Cargo compiles the scripts in `web/` for WebView2 before embedding them. Windows integration tests and their fixtures live in `tests/windows/`. Release tooling and its tests are under `scripts/`.

For publishing, see the [release guide](publishing.md).
