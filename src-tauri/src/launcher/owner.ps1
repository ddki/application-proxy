# Only numeric process IDs and loopback port numbers arrive on stdin.
# Never pass credentials or a remote endpoint to this process.
$ErrorActionPreference = 'Stop'
function Test-LaunchOwner([int]$root, [int]$client, [int]$server) {
    $socket = @(Get-NetTCPConnection -LocalAddress 127.0.0.1 -LocalPort $client -RemoteAddress 127.0.0.1 -RemotePort $server -State Established)
    if ($socket.Count -ne 1) { return $false }
    $owner = $socket[0].OwningProcess
    $limit = $socket[0].CreationTime
    for ($depth = 0; $depth -lt 32; $depth++) {
        $process = Get-CimInstance Win32_Process -Filter "ProcessId=$owner" -Property ParentProcessId,CreationDate
        if (!$process -or !$process.CreationDate -or $process.CreationDate -gt $limit) { return $false }
        if ($owner -eq $root) { return $true }
        $limit = $process.CreationDate
        $owner = $process.ParentProcessId
        if (!$owner) { return $false }
    }
    return $false
}

while ($null -ne ($line = [Console]::ReadLine())) {
    try {
        $parts = $line.Split(' ')
        $ok = Test-LaunchOwner $parts[0] $parts[1] $parts[2]
        [Console]::WriteLine([int]$ok)
    } catch {
        [Console]::WriteLine(0)
    }
}
