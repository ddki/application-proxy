# Embedded in the executable and run by Windows PowerShell 5.1.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$repo = 'ddki/application-proxy'

function Get-ReleaseCandidate($release, [version]$current) {
    if ($release.draft -ne $false -or $release.prerelease -ne $false) { return }
    if ($release.tag_name -cnotmatch '^v(0|[1-9][0-9]{0,2})\.(0|[1-9][0-9]{0,2})\.(0|[1-9][0-9]{0,4})\z') { return }
    $versionText = $release.tag_name.Substring(1)
    $version = [version]$versionText
    if ($version -le $current -or $version.Major -gt 255 -or $version.Minor -gt 255 -or $version.Build -gt 65535) { return }
    $name = 'application-proxy_' + $versionText + '_x64.msi'
    $assets = @($release.assets | Where-Object { $_.name -ceq $name })
    $asset = $assets[0]
    $url = 'https://github.com/' + $repo + '/releases/download/' + $release.tag_name + '/' + $name
    if ($assets.Count -ne 1 -or $asset.state -ne 'uploaded' -or $asset.browser_download_url -cne $url -or
        $asset.digest -cnotmatch '^sha256:[a-f0-9]{64}\z' -or $asset.size -lt 1 -or $asset.size -gt 134217728) {
        throw 'Unexpected release asset'
    }
    return @{Version=$versionText; Url=$url; Hash=$asset.digest.Substring(7); Size=[long]$asset.size}
}

function Get-LatestRelease {
    $request = [Net.HttpWebRequest]::Create('https://api.github.com/repos/' + $repo + '/releases/latest')
    $request.UserAgent = 'Application-Proxy'
    $request.Accept = 'application/vnd.github+json'
    $request.AllowAutoRedirect = $false
    $request.Timeout = 15000
    $request.ReadWriteTimeout = 15000
    try { $response = $request.GetResponse() }
    catch [Net.WebException] {
        if ($_.Exception.Response.StatusCode -eq 404) { return }
        throw
    }
    try {
        if ([int]$response.StatusCode -ne 200) { throw 'Unexpected API status' }
        $reader = [IO.StreamReader]::new($response.GetResponseStream())
        Get-ReleaseCandidate ($reader.ReadToEnd() | ConvertFrom-Json) $env:AP_CURRENT
    } finally { $response.Dispose() }
}

function Save-ReleaseAsset($candidate, $file) {
    $url = [uri]$candidate.Url
    for ($i=0; $i -lt 4; $i++) {
        if ($url.Scheme -ne 'https' -or !$url.IsDefaultPort -or
            $url.Host -notin @('github.com','release-assets.githubusercontent.com','objects.githubusercontent.com')) {
            throw 'Invalid download location'
        }
        $request = [Net.HttpWebRequest]::Create($url)
        $request.UserAgent = 'Application-Proxy'
        $request.AllowAutoRedirect = $false
        $request.Timeout = 30000
        $request.ReadWriteTimeout = 30000
        $response = $request.GetResponse()
        try {
            if ([int]$response.StatusCode -in 301,302,303,307,308) {
                $url = [uri]::new($url, $response.Headers['Location'])
                continue
            }
            if ([int]$response.StatusCode -ne 200 -or $response.ContentLength -ne $candidate.Size) { throw 'Unexpected size' }
            $output = [IO.File]::Open($file,'CreateNew','Write','None')
            try { $response.GetResponseStream().CopyTo($output) } finally { $output.Dispose() }
            return
        } finally { $response.Dispose() }
    }
    throw 'Excessive redirects'
}

function Test-Installer($candidate, $file) {
    $stream = [IO.File]::OpenRead($file)
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        if ($stream.Length -ne $candidate.Size -or
            [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','') -ne $candidate.Hash) { throw 'Digest mismatch' }
    } finally { $sha.Dispose(); $stream.Dispose() }
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $installer.OpenDatabase($file, 0)
    $view = $db.OpenView('SELECT * FROM Property')
    [void]$view.Execute()
    $properties = @{}
    while ($row = $view.Fetch()) { $properties[$row.StringData(1)] = $row.StringData(2) }
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($view)
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($db)
    if ($properties.ProductVersion -cne $candidate.Version -or $properties.ProductName -cne 'Application Proxy' -or
        $properties.UpgradeCode -ne '{016FC5F5-354D-52E3-9175-4D117E1F2791}') { throw 'Incorrect upgrade package' }
}

function Invoke-DesktopUpdate {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $candidate = Get-LatestRelease
    if (!$env:AP_EXPECTED) {
        if ($candidate) { [Console]::WriteLine($candidate.Version) }
        return
    }
    if (!$candidate -or $candidate.Version -cne $env:AP_EXPECTED) { throw 'Release changed' }
    $parent = Get-Process -Id ([int]$env:AP_PARENT)
    $file = Join-Path ([IO.Path]::GetTempPath()) ('application-proxy-' + [guid]::NewGuid() + '.msi')
    try {
        Save-ReleaseAsset $candidate $file
        $lock = [IO.File]::Open($file,'Open','Read','Read')
        Test-Installer $candidate $file
        [Console]::WriteLine('ready')
        if ([Console]::ReadLine() -cne 'install' -or !$parent.WaitForExit(90000)) { return }
        $process = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\msiexec.exe') -ArgumentList ('/i "' + $file + '" /passive /norestart') -PassThru -Wait
        if ($process.ExitCode -notin 0,3010) {
            Add-Type -AssemblyName System.Windows.Forms
            [void][Windows.Forms.MessageBox]::Show('Installation failed (' + $process.ExitCode + ').', 'Application Proxy')
        }
    } finally {
        if ($lock) { $lock.Dispose() }
        if ([IO.File]::Exists($file)) { [IO.File]::Delete($file) }
    }
}

try { Invoke-DesktopUpdate } catch { exit 1 }
