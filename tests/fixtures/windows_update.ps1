# Exercise the embedded Windows updater with the built MSI. No installer is launched.
$ErrorActionPreference = 'Stop'
$source = Get-Content -LiteralPath src-tauri/src/updates.ps1 -Raw
$boundary = $source.LastIndexOf('try { Invoke-DesktopUpdate }')
if ($boundary -lt 0) { throw 'Missing entry point' }
. ([scriptblock]::Create($source.Substring(0,$boundary)))

function Assert-Rejected([scriptblock]$action) {
    try { & $action } catch { return }
    throw 'Accepted invalid input'
}
$version = (Get-Content -LiteralPath package.json -Raw | ConvertFrom-Json).version
$name = "application-proxy_${version}_x64.msi"
$file = (Resolve-Path -LiteralPath "target/windows/$name").Path
$hash = (Get-Content -LiteralPath "$file.sha256" -Raw).Trim().ToLowerInvariant()
$asset = @{
    name=$name; state='uploaded'; digest=('sha256:'+$hash); size=(Get-Item -LiteralPath $file).Length
    browser_download_url="https://github.com/ddki/application-proxy/releases/download/v$version/$name"
}
$release = @{tag_name="v$version";draft=$false;prerelease=$false;assets=@($asset)}
$next = Get-ReleaseCandidate $release '0.0.0'
if ($next.Version -cne $version) { throw 'Missing update' }
if ((Get-ReleaseCandidate $release $version) -or (Get-ReleaseCandidate $release '255.255.65535')) { throw 'Accepted downgrade' }
$release.prerelease=$true
if (Get-ReleaseCandidate $release '0.0.0') { throw 'Accepted prerelease' }
$release.prerelease=$false
$release.draft=$true
if (Get-ReleaseCandidate $release '0.0.0') { throw 'Accepted draft' }
$release.draft=$false
$release.assets=@($asset,$asset)
Assert-Rejected { Get-ReleaseCandidate $release '0.0.0' }
$release.assets=@($asset)
$asset.name='application-proxy.msi'
Assert-Rejected { Get-ReleaseCandidate $release '0.0.0' }
$asset.name=$name
$asset.browser_download_url='https://example.invalid/substitute.msi'
Assert-Rejected { Get-ReleaseCandidate $release '0.0.0' }
$asset.browser_download_url=$next.Url
$asset.digest=$null
Assert-Rejected { Get-ReleaseCandidate $release '0.0.0' }
$guard = [IO.File]::Open($file,'Open','Read','Read')
try {
    Test-Installer $next $file
    $next.Size++
    Assert-Rejected { Test-Installer $next $file }
    $next.Size--
    $next.Hash='0'*64
    Assert-Rejected { Test-Installer $next $file }
    $next.Hash=$hash
    $next.Version='9.9.9.9'
    Assert-Rejected { Test-Installer $next $file }
} finally { $guard.Dispose() }
Write-Output 'Update validation OK: stable version, source, size, hash, MSI identity and version'
