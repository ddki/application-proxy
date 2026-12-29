#requires -Version 7.3
param(
    [switch]$VerifyOnly,
    [string]$PackageDirectory = (Join-Path $PWD 'target\windows')
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Windows Installer is required' }

function Get-SingleMsiRecord([string]$sql) {
    $view = $database.OpenView($sql)
    [void]$view.Execute()
    $row = $view.Fetch()
    if (!$row -or $view.Fetch()) { throw 'Expected exactly one MSI record' }
    return ,$row
}

$metadata = cargo metadata --locked --format-version 1 --no-deps | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata unavailable' }
$version = ($metadata.packages | Where-Object name -eq 'application-proxy').version
$output = $PackageDirectory
$baseName = "application-proxy_${version}_x64"
$original = Join-Path $output "$baseName.exe"
$msi = Join-Path $output "$baseName.msi"
$digest = "$msi.sha256"

function New-DesktopBundle {
    mise run build -- --no-sign
    if ($LASTEXITCODE -ne 0) { throw 'Cannot build desktop executable' }
    $release = New-Item -ItemType Directory -Path (Join-Path $stage 'release')
    Copy-Item -LiteralPath (Join-Path $metadata.target_directory 'release\application-proxy.exe') -Destination $release.FullName
    $env:CARGO_TARGET_DIR = $stage
    mise exec -- pnpm exec tauri bundle --ci --bundles msi --no-sign --no-binary-patching
    if ($LASTEXITCODE -ne 0) { throw 'Cannot build desktop MSI' }
    $files = @(Get-ChildItem -LiteralPath (Join-Path $release 'bundle\msi') -File -Filter '*.msi')
    if ($files.Count -ne 1) { throw 'Expected exactly one desktop MSI' }
    [void](New-Item -ItemType Directory -Path $output -Force)
    Copy-Item -LiteralPath (Join-Path $release 'application-proxy.exe') -Destination $original -Force
    Copy-Item -LiteralPath $files[0].FullName -Destination $msi -Force
}

function Test-DesktopBundle {
    $packageHash = (Get-FileHash -LiteralPath $msi).Hash
    if ($VerifyOnly -and (Get-Content -Raw -LiteralPath $digest).Trim() -ne $packageHash) {
        throw 'MSI SHA256 mismatch'
    }
    foreach ($artifact in $original, $msi) {
        if ((Get-AuthenticodeSignature -LiteralPath $artifact).Status -ne 'NotSigned') {
            throw 'Expected an unsigned Windows desktop package'
        }
    }
    $hash = (Get-FileHash -LiteralPath $original).Hash
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = $installer.OpenDatabase($msi, 0)
    $property = Get-SingleMsiRecord 'SELECT `Value` FROM `Property` WHERE `Property` = ''ProductVersion'''
    if ($property.StringData(1) -ne $version) { throw 'Incorrect MSI version' }
    $file = Get-SingleMsiRecord 'SELECT `File`, `FileName`, `FileSize` FROM `File`'
    $id = $file.StringData(1)
    if ($id -notmatch '^[a-zA-Z_][a-zA-Z0-9_.]*$' -or
        ($file.StringData(2) -split '\|')[-1] -ne 'application-proxy.exe' -or
        $file.IntegerData(3) -ne (Get-Item -LiteralPath $original).Length) {
        throw 'Unexpected desktop payload'
    }
    $media = Get-SingleMsiRecord 'SELECT `Cabinet` FROM `Media`'
    if ($media.StringData(1) -notmatch '^#([a-zA-Z0-9_.-]+)$') { throw 'Missing embedded cabinet' }
    $cabinet = $Matches[1]
    $row = Get-SingleMsiRecord ('SELECT `Data` FROM `_Streams` WHERE `Name` = ''{0}''' -f $cabinet)
    $cab = Join-Path $stage 'payload.cab'
    # msiReadStreamBytes returns a string with one character per byte.
    $stream = [IO.File]::Create($cab)
    try {
        while ($chunk = $row.ReadStream(1, 65536, 1)) {
            $stream.Write([Text.Encoding]::Latin1.GetBytes($chunk))
        }
    } finally {
        $stream.Dispose()
    }
    $payload = New-Item -ItemType Directory -Path (Join-Path $stage 'payload')
    & "$env:SystemRoot\System32\expand.exe" $cab "-F:$id" $payload.FullName | Out-Null
    # expand may retain the cabinet name for a single-file archive.
    $extracted = @(Get-ChildItem -LiteralPath $payload.FullName -File)
    if ($LASTEXITCODE -ne 0 -or $extracted.Count -ne 1 -or
        (Get-FileHash -LiteralPath $extracted[0].FullName).Hash -ne $hash) {
        throw 'Embedded executable differs from the tested build'
    }
    if (!$VerifyOnly) { Set-Content -LiteralPath $digest -Value $packageHash -Encoding ascii }
    Write-Output "Windows desktop $version (unsigned), EXE SHA256 $hash"
    Write-Output "MSI SHA256 $packageHash"
    Write-Output "Artifacts $baseName.exe, $baseName.msi"
}

$stage = [IO.Directory]::CreateTempSubdirectory('application-proxy-msi-').FullName
try {
    if (!$VerifyOnly) { New-DesktopBundle }
    Test-DesktopBundle
} finally {
    $resolved = (Resolve-Path -LiteralPath $stage).Path
    if ($resolved -eq $stage -and (Split-Path -Parent $resolved) -eq [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetTempPath()) -and
        (Split-Path -Leaf $resolved) -like 'application-proxy-msi-*') {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
