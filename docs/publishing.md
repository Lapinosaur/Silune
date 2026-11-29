# Publishing Silune

GitHub Actions runs the Windows checks on pushes and pull requests. Build and test commands use the committed dependency lockfile. Release compilation receives the repository slug through SILUNE_UPDATE_REPOSITORY.

1. Update the Cargo package version and Cargo.lock, then add English release notes to docs/releases/vX.Y.Z.md.
2. Run **Publish stable release** from the default branch. The workflow tests the code, compiles the executable, checks the 10,000,000-byte budget and hashes the final download. It creates a draft and publishes the stable release with Silune.exe and SHA256SUMS.txt. An existing release is never replaced. If draft publication fails, inspect the draft before completing it.
Check the download with `Get-FileHash .\Silune.exe -Algorithm SHA256` and compare it with SHA256SUMS.txt. The checksum verifies the published bytes. Authenticode signing requires a separate signing identity.
