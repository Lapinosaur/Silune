param([string]$OutputDirectory = "$PSScriptRoot\dist")
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $buildTarget = Join-Path $PSScriptRoot 'target'
    if ($env:CARGO_TARGET_DIR) { $buildTarget = [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) }
    npm.cmd ci --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) { throw 'Could not install the locked TypeScript compiler.' }
    cargo test --locked
    if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Build failed. Install Rust MSVC and Visual Studio C++ Build Tools.' }
    New-Item -ItemType Directory -Force $OutputDirectory | Out-Null
    Copy-Item (Join-Path $buildTarget "x86_64-pc-windows-msvc\release\silune.exe") "$OutputDirectory\Silune.exe" -Force
    $exe = Get-Item "$OutputDirectory\Silune.exe"
    Write-Host ('Silune.exe: {0:N0} bytes ({1:N2} MB)' -f $exe.Length, ($exe.Length / 1000000))
    if ($exe.Length -gt 10000000) { throw '10 MB application budget exceeded.' }
} finally { Pop-Location }
