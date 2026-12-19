#requires -Version 7.3
param([Parameter(Mandatory)][string]$Tag)
$ErrorActionPreference = 'Stop'
if ($Tag -cnotmatch '^v(0|[1-9][0-9]{0,2})\.(0|[1-9][0-9]{0,2})\.(0|[1-9][0-9]{0,4})\z') {
    throw 'Expected a stable vMAJOR.MINOR.PATCH tag'
}
$version = [version]$Tag.Substring(1)
if ($version.Major -gt 255 -or $version.Minor -gt 255 -or $version.Build -gt 65535) { throw 'Version exceeds MSI limits' }

# Update only the two workspace members. Never refresh third-party dependencies.
function Set-VersionField($file, $pattern) {
    $source = Get-Content -LiteralPath $file -Raw
    if ([regex]::Matches($source, $pattern).Count -ne 1) { throw "Missing or ambiguous version in $file" }
    $updated = [regex]::Replace($source, $pattern, { param($m) $m.Groups[1].Value + $version + '"' })
    Set-Content -LiteralPath $file -Value $updated -NoNewline -Encoding utf8
}
Set-VersionField 'Cargo.toml' '(\[workspace\.package\]\r?\nversion = ")[^"]+"'
Set-VersionField 'package.json' '(?m)^(  "version": ")[^"]+"'
foreach ($name in 'application-proxy','proxy-core') {
    Set-VersionField 'Cargo.lock' ('(name = "' + $name + '"\r?\nversion = ")[^"]+"')
}

# Use upstream registries on GitHub runners, retaining the project's tool pins.
if ($env:GITHUB_ACTIONS -eq 'true') {
    $mise = Get-Content -LiteralPath mise.toml -Raw
    $start = $mise.IndexOf('[tools]')
    if ($start -lt 0) { throw 'Missing mise tools' }
    Set-Content -LiteralPath mise.toml -Value $mise.Substring($start) -NoNewline
    Set-Content -LiteralPath .cargo/config.toml -Value '# Use crates.io on the runner'
}
Write-Output "Prepared Windows release $version"
