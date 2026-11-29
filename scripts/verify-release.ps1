$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    python scripts/release_assets.py
    if ($LASTEXITCODE -ne 0) { throw 'Release asset validation failed.' }
    $tag = python scripts/release_assets.py --tag
    if ($LASTEXITCODE -ne 0) { throw 'Invalid Cargo metadata.' }
    $version = $tag.Substring(1)
    $info = (Get-Item -LiteralPath dist/Silune.exe).VersionInfo
    if ($info.ProductName -cne 'Silune' -or $info.OriginalFilename -cne 'Silune.exe' -or
        $info.ProductVersion -cne $version -or $info.FileVersion -cne $version) {
      throw "Executable identity or version differs from Silune $tag."
    }
} finally { Pop-Location }
