$ErrorActionPreference = 'Stop'
$fixed = @([IO.DriveInfo]::GetDrives() | Where-Object { $_.DriveType -eq 'Fixed' } | ForEach-Object { $_.Name })
$icons = $true
try { Add-Type -AssemblyName System.Drawing } catch { $icons = $false }
$known = @{}
$script:limited = $false
$script:remaining = 12000
function Get-ProgramIcon($path) {
    if (!$icons) { return }
    $icon = $bitmap = $bytes = $null
    try {
        $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($path)
        if (!$icon) { return }
        $bitmap = $icon.ToBitmap()
        $bytes = [IO.MemoryStream]::new()
        $bitmap.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Png)
        if ($bytes.Length -le 8192) { [Convert]::ToBase64String($bytes.ToArray()) }
    } catch {
        # Missing or invalid icon resources do not invalidate an executable.
    } finally {
        if ($bytes) { $bytes.Dispose() }
        if ($bitmap) { $bitmap.Dispose() }
        if ($icon) { $icon.Dispose() }
    }
}
function Read-ProgramFolder([string]$folder, [int]$depth) {
    if ($folder -notmatch '^[A-Za-z]:\\.' -or $fixed -notcontains $folder.Substring(0,3)) {
        $script:limited = $true
        return
    }
    try {
        $dir = [IO.DirectoryInfo]::new($folder)
        if (!$dir.Exists -or $dir.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            $script:limited = $true
            return
        }
        foreach ($file in $dir.EnumerateFileSystemInfos()) {
            if (--$script:remaining -lt 0 -or $known.Count -ge 1000) { $script:limited = $true; break }
            if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
            if ($file -is [IO.DirectoryInfo]) {
                if ($depth -gt 0) { Read-ProgramFolder $file.FullName ($depth - 1) }
            } elseif ($file.Extension -eq '.exe') {
                Add-LocalApplication $file.BaseName $file.FullName
            }
        }
    } catch { $script:limited = $true }
}
function Add-LocalApplication($caption, $path) {
    if (!$path) { return }
    $path = [Environment]::ExpandEnvironmentVariables($path.Trim().Trim('"'))
    if ($path -notmatch '^[a-zA-Z]:\\.+\.exe$' -or $fixed -notcontains $path.Substring(0,3)) { return }
    if ([IO.Path]::GetFileName($path) -match '^(unins[t0-9]|uninstall|msiexec|rundll32|update\.exe)') { return }
    if ($known.ContainsKey($path) -or ![IO.File]::Exists($path)) { return }
    if ($known.Count -ge 1000) { $script:limited = $true; return }
    $known[$path] = $true
    ,@([string]$caption, $path, (Get-ProgramIcon $path))
}
function Get-StoreIcon($item) {
    if (!$icons) { return }
    $source = $bitmap = $bytes = $null
    try {
        $root = $item.ExtendedProperty('System.AppUserModel.PackageInstallPath')
        $logo = $item.ExtendedProperty('System.Tile.SmallLogoPath')
        if (!$root -or !$logo -or $root -notmatch '^[A-Za-z]:\\' -or $fixed -notcontains $root.Substring(0,3)) { return }
        $path = [IO.Path]::GetFullPath([IO.Path]::Combine($root, $logo))
        if (!$path.StartsWith($root.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) { return }
        $stem = [IO.Path]::GetFileNameWithoutExtension($path)
        $dir = [IO.Path]::GetDirectoryName($path)
        $assets = [IO.Directory]::GetFiles($dir, "$stem*.png")
        $file = $assets | Where-Object {
            [IO.Path]::GetFileName($_).StartsWith($stem + '.', [StringComparison]::OrdinalIgnoreCase)
        } | Sort-Object {
            switch -Regex ([IO.Path]::GetFileName($_)) {
                'targetsize-(48|44)_altform-unplated' { 0; break }
                'targetsize-(48|44)\D' { 1; break }
                'scale-100\.' { 2; break }
                'targetsize-(64|32)\D' { 3; break }
                default { 4 }
            }
        } | Select-Object -First 1
        if (!$file -or [IO.FileInfo]::new($file).Length -gt 2097152) { return }
        $source = [Drawing.Image]::FromFile($file)
        $bitmap = [Drawing.Bitmap]::new($source, 44, 44)
        $bytes = [IO.MemoryStream]::new()
        $bitmap.Save($bytes, [Drawing.Imaging.ImageFormat]::Png)
        if ($bytes.Length -le 8192) { [Convert]::ToBase64String($bytes.ToArray()) }
    } catch {
        # Windows can register resource-qualified logos without a readable PNG.
    } finally {
        if ($bytes) { $bytes.Dispose() }
        if ($bitmap) { $bitmap.Dispose() }
        if ($source) { $source.Dispose() }
    }
}
$items = @(
    try {
        $apps = (New-Object -ComObject Shell.Application).Namespace('shell:AppsFolder')
        foreach ($item in $apps.Items()) {
            try {
                $id = [string]$item.Path
                if ($id -notmatch '^[a-z0-9.-]+_[a-z0-9]{13}![a-z0-9.-]+$' -or $known.ContainsKey($id)) { continue }
                if ($known.Count -ge 1000) { $script:limited = $true; break }
                $known[$id] = $true
                ,@([string]$item.Name, "shell:AppsFolder\$id", (Get-StoreIcon $item))
            } catch { $script:limited = $true }
        }
    } catch { $script:limited = $true }
    $shell = New-Object -ComObject WScript.Shell -ErrorAction SilentlyContinue
    if ($shell) {
        foreach ($folder in 'Programs','CommonPrograms') {
            $root = [Environment]::GetFolderPath($folder)
            if (!$root -or $root -notmatch '^[A-Za-z]:\\') { continue }
            foreach ($link in Get-ChildItem -LiteralPath $root -Filter '*.lnk' -File -Depth 5 -ErrorAction SilentlyContinue) {
                try {
                    $shortcut = $shell.CreateShortcut($link.FullName)
                    Add-LocalApplication $link.BaseName $shortcut.TargetPath
                } catch { continue }
            }
        }
    }
    foreach ($base in 'HKCU:\Software','HKLM:\Software','HKLM:\Software\WOW6432Node') {
        $key = $base + '\Microsoft\Windows\CurrentVersion\App Paths'
        foreach ($app in Get-ChildItem -LiteralPath $key -ErrorAction SilentlyContinue) {
            try { Add-LocalApplication $app.PSChildName $app.GetValue('') } catch { continue }
        }
    }
    foreach ($folder in (ConvertFrom-Json -InputObject $env:APP_PROXY_FOLDERS)) {
        Read-ProgramFolder $folder 2
    }
)
$result = @{ entries = $items; limited = $script:limited }
$json = ConvertTo-Json -InputObject $result -Depth 4 -Compress
$bytes = [Text.Encoding]::UTF8.GetBytes($json)
[Console]::OpenStandardOutput().Write($bytes,0,$bytes.Length)
