$ErrorActionPreference = 'Stop'
$workspace = Join-Path ([IO.Path]::GetTempPath()) ('silune-audit-' + [guid]::NewGuid())
New-Item $workspace -ItemType Directory | Out-Null
try {
    $zip = Join-Path $workspace 'gitleaks.zip'
    $url = 'https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_windows_x64.zip'
    Invoke-WebRequest $url -OutFile $zip
    if ((Get-FileHash $zip).Hash -ne 'D29144DEFF3A68AA93CED33DDDF84B7FDC26070ADD4AA0F4513094C8332AFC4E') {
        throw 'Secret scanner checksum mismatch.'
    }
    Expand-Archive -LiteralPath $zip -DestinationPath $workspace
    $scanner = Join-Path $workspace 'gitleaks.exe'
    $repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
    & $scanner git $repo --log-opts=--all --redact=100 --no-banner
    if ($LASTEXITCODE -ne 0) { throw 'Secret scan of repository history failed.' }
    $strings = Join-Path $workspace 'strings'
    New-Item $strings -ItemType Directory | Out-Null
    $binary = [IO.File]::ReadAllBytes((Join-Path $repo 'dist/Silune.exe'))
    $decodings = @([Text.Encoding]::GetEncoding(28591), [Text.Encoding]::Unicode)
    $writer = [IO.StreamWriter]::new((Join-Path $strings 'release.txt'))
    try {
        foreach ($encoding in $decodings) {
            $offsets = if ($encoding.CodePage -eq 1200) { @(0,1) } else { @(0) }
            foreach ($offset in $offsets) {
                $text = $encoding.GetString($binary, $offset, $binary.Length - $offset)
                foreach ($match in [regex]::Matches($text, '[ -~]{8,}')) {
                    $writer.WriteLine($match.Value)
                }
            }
        }
    } finally { $writer.Dispose() }
    & $scanner dir $strings --redact=100 --no-banner
    if ($LASTEXITCODE -ne 0) { throw 'Secret scan of release executable failed.' }
} finally {
    if ((Split-Path -Parent $workspace) -eq ([IO.Path]::GetTempPath()).TrimEnd('\') -and
        (Split-Path -Leaf $workspace) -match '^silune-audit-[0-9a-f-]{36}$') {
        Remove-Item -LiteralPath $workspace -Recurse -Force
    }
}
