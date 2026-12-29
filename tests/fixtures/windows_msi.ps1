#requires -Version 7.3
# The bundle task has already produced the files. Never modify them here.
$ErrorActionPreference = 'Stop'
$scriptPath = Join-Path $PWD 'scripts\package-windows.ps1'
& $scriptPath -VerifyOnly

$copy = [IO.Directory]::CreateTempSubdirectory('application-proxy-tamper-').FullName
try {
    $version = (Get-Content -LiteralPath package.json -Raw | ConvertFrom-Json).version
    $name = "application-proxy_${version}_x64.msi"
    $msi = Join-Path $copy $name
    Copy-Item -LiteralPath "target\windows\$name", "target\windows\$name.sha256" -Destination $copy
    [IO.File]::AppendAllText($msi, 'changed')
    try {
        & $scriptPath -VerifyOnly -PackageDirectory $copy
        throw 'Modified MSI was accepted'
    } catch {
        if ($_.Exception.Message -ne 'MSI SHA256 mismatch') { throw }
        Write-Output 'Modified MSI rejected'
    }
} finally {
    Remove-Item -LiteralPath $msi, "$msi.sha256" -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $copy
}
