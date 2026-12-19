#requires -Version 7.3
# Exercise a separate Tauri identifier and WebView2 profile. No input is sent
# to the user's running application, desktop, or any of the scanned programs.
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Requires Windows with WebView2' }
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [Windows.Automation.AutomationElement]::RootElement
$all = [Windows.Automation.Condition]::TrueCondition
$children = [Windows.Automation.TreeScope]::Children
$descendants = [Windows.Automation.TreeScope]::Descendants

function Wait-ForUi($description, [scriptblock]$read) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw "App exited ($($app.ExitCode)) while waiting for $description" }
        try {
            $found = & $read
            if ($found) { return $found }
        } catch [Windows.Automation.ElementNotAvailableException] {}
        Start-Sleep -Milliseconds 120
    } while ($timer.Elapsed.TotalSeconds -lt 20)
    if (!$window) { throw "Timed out waiting for $description" }
    $controls = $window.FindAll($descendants, $all)
    $buttons = $controls | Where-Object { $_.Current.ControlType -eq [Windows.Automation.ControlType]::Button -and $_.Current.Name -match '^(添加应用|扫描目录|选择文件|仅显示商店应用|取消|重新扫描|重试|关闭)$' }
    $labels = ($buttons | ForEach-Object { $_.Current.Name }) -join ','
    throw "Timed out waiting for $description (controls $labels, checkboxes $(@(Get-AppChecks).Count))"
}

function Find-Widget($name, $kind = 'Button') {
    $match = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, $name)
    Wait-ForUi "$kind $name" {
        foreach ($item in $window.FindAll($descendants, $match)) {
            if ($item.Current.ControlType.ProgrammaticName -eq "ControlType.$kind" -and $item.Current.IsEnabled) {
                return $item
            }
        }
    }
}

function Invoke-Widget($name) {
    $widget = Find-Widget $name
    # aria-pressed exposes a TogglePattern in WebView2.
    $pattern = $null
    if ($widget.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        $pattern.Toggle()
    } else {
        $widget.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
}

function Set-FieldValue($name, $value, $kind = 'Edit') {
    $widget = Find-Widget $name $kind
    $widget.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($value)
}

function Get-AppChecks {
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::CheckBox)
    $window.FindAll($descendants, $condition) | Where-Object { $_.Current.IsEnabled }
}

function Test-Window([bool]$restart) {
    $stderr = Join-Path $stage 'desktop-stderr.log'
    $app = Start-Process -FilePath $exe -WindowStyle Hidden -PassThru -RedirectStandardError $stderr
    try {
        $mine = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::ProcessIdProperty, [int]$app.Id)
        $window = Wait-ForUi 'Tauri window' {
            $root.FindAll($children, $mine) | Where-Object { $_.Current.ClassName -eq 'Tauri Window' }
        }
        $null = Wait-ForUi 'isolated configuration' { Test-Path -LiteralPath (Join-Path $profileDir 'writer.lock') }
        $launchTab = Find-Widget '快速启动' 'TabItem'
        if (!$launchTab.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected) {
            throw 'Expected launchpad on startup'
        }
        if (!$restart) {
            $catalogFile = Join-Path $cacheDir 'applications-v2.json'
            $null = Wait-ForUi 'catalog created' { Test-Path -LiteralPath $catalogFile }
            $catalog = (Get-Content -LiteralPath $catalogFile -Encoding utf8 -Raw | ConvertFrom-Json).index.entries
            $stores = @($catalog | Where-Object { $_[1] -like 'shell:AppsFolder*' })
            Invoke-Widget '添加应用'
            $null = Find-Widget '选择文件'
            $null = Wait-ForUi 'application list' { @(Get-AppChecks).Count -gt 0 }
            if ($stores.Count) {
                Invoke-Widget '仅显示商店应用'
                $storeChecks = Wait-ForUi 'registered package entries' {
                    $checks = @(Get-AppChecks)
                    if ($checks.Count -eq $stores.Count) { $checks }
                }
                @($storeChecks)[0].GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
                $null = Find-Widget '已选 1 个应用'
                Write-Output "Windows WebView2: Store filter and selection OK ($($stores.Count) entries)"
            }
            Invoke-Widget '取消'
        }
        $null = Wait-ForUi 'switch to rules' {
            $rulesTab = Find-Widget '应用规则' 'TabItem'
            $select = $rulesTab.GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern)
            if ($select.Current.IsSelected) { return $true }
            $select.Select()
        }
        if (!$restart) {
            Invoke-Widget '添加代理'
            Set-FieldValue '代理名称' 'Test Office'
            Set-FieldValue '主机地址' '127.0.0.1'
            Set-FieldValue '端口' '8080' 'Spinner'
            Invoke-Widget '保存'
            Invoke-Widget '添加规则'
            $checks = Wait-ForUi 'two scanned programs' {
                $visible = @(Get-AppChecks)
                if ($visible.Count -ge 2) { $visible }
            }
            foreach ($index in 0, 1) {
                $checks[$index].GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
                $null = Find-Widget "已选 $($index + 1) 个应用"
            }
            Invoke-Widget '已选 2 个应用'
            $null = Find-Widget '显示全部'
            $selected = @(Get-AppChecks)
            if ($selected.Count -ne 2) { throw 'Unexpected selection count' }
            foreach ($box in $selected) {
                $state = $box.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState
                if ($state -ne 'On') { throw 'Checkbox state lost' }
            }
            Invoke-Widget '保存 2 条规则'
        }
        $null = Wait-ForUi 'two saved rules' {
            @($window.FindAll($descendants, $all) | Where-Object { $_.Current.Name -like '编辑规则 *' }).Count -eq 2
        }
        $names = $window.FindAll($descendants, $all) | ForEach-Object { $_.Current.Name }
        if (!($names -like '仅通过本工具启动*') -or $names -contains '启用') { throw 'Unexpected system capability' }
        if (!$restart) {
            $pin = $names | Where-Object { $_ -like '固定到快速启动 *' } | Select-Object -First 1
            if (!$pin) { throw 'Pin action missing' }
            Invoke-Widget $pin
            $null = Wait-ForUi 'persisted shortcut' {
                (Get-Content -LiteralPath $configFile -Encoding UTF8 -Raw | ConvertFrom-Json).shortcuts.Count -eq 1
            }
        }
        $saved = Get-Content -LiteralPath $configFile -Encoding UTF8 -Raw | ConvertFrom-Json
        if ($saved.shortcuts.Count -ne 1 -or $saved.rules.Count -ne 2 -or $saved.proxies.Count -ne 1 -or
            $saved.rules[0].app.appKey -eq $saved.rules[1].app.appKey -or
            ($saved.rules | Where-Object { $_.proxyId -ne $saved.proxies[0].id })) { throw 'Invalid saved rules' }
        $cacheFile = Join-Path $cacheDir 'applications-v2.json'
        $stamp = (Get-Item -LiteralPath $cacheFile).LastWriteTimeUtc
        if ($restart -and $stamp -ne $initialStamp) { throw 'Startup rewrote a valid cache' }
        Invoke-Widget '添加规则'
        $null = Find-Widget '扫描目录'
        $null = Wait-ForUi 'existing applications disabled' {
            $widgets = $window.FindAll($descendants, $all)
            $disabled = @($widgets | Where-Object { $_.Current.ControlType -eq [Windows.Automation.ControlType]::CheckBox -and !$_.Current.IsEnabled })
            $disabled.Count -ge 2 -and @($widgets | Where-Object { $_.Current.Name -eq '已有规则' }).Count -eq 2
        }
        if ((Get-Item -LiteralPath $cacheFile).LastWriteTimeUtc -ne $stamp) { throw 'Reopening triggered a rescan' }
        Invoke-Widget '取消'
        $null = Find-Widget '添加规则'
        if (Get-NetTCPConnection -State Listen | Where-Object OwningProcess -eq $app.Id) { throw 'Unexpected listener' }
        $window.GetCurrentPattern([Windows.Automation.WindowPattern]::Pattern).Close()
        Invoke-Widget '取消'
        Invoke-Widget '设置'
        if (!$restart) {
            $marker = Join-Path $profileDir 'close-to-tray'
            foreach ($expected in $true, $false) {
                $toggle = Wait-ForUi 'background toggle' {
                    $item = $window.FindAll($descendants, $all) |
                        Where-Object { $_.Current.Name -eq '后台常驻' -and $_.Current.IsEnabled -and
                            $_.GetSupportedPatterns().ProgrammaticName -contains 'TogglePatternIdentifiers.Pattern' } |
                        Select-Object -First 1
                    if ($item) { $item.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern) }
                }
                $toggle.Toggle()
                $null = Wait-ForUi "tray preference $expected" { (Test-Path -LiteralPath $marker) -eq $expected }
            }
        }
        Invoke-Widget '退出应用'
        Invoke-Widget '确认退出'
        if (!$app.WaitForExit(20000) -or $app.ExitCode -ne 0) { throw 'Unclean exit' }
    } finally {
        if (!$app.HasExited) { $app.Kill(); $app.WaitForExit() }
        if ($app.ExitCode -ne 0) { Get-Content -LiteralPath $stderr -Tail 8 }
        $app.Dispose()
    }
}

# Build a copy with a distinct app ID and binary name. Cargo still verifies the
# original lockfile. Only this child process receives the temporary WebView2 path.
$id = 'dev.application-proxy.test-' + [Guid]::NewGuid().ToString('N')
$profileDir = Join-Path ([Environment]::GetFolderPath('ApplicationData')) $id
$cacheDir = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) $id
$configFile = Join-Path $profileDir 'config.json'
$stage = Join-Path (Join-Path $PWD 'target') $id
$created = @($stage, $profileDir, $cacheDir)
foreach ($path in $created) {
    if (Test-Path -LiteralPath $path) { throw 'Test path already exists' }
}
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $cacheDir 'webview'
try {
    $src = Join-Path $stage 'src-tauri'
    $null = New-Item -ItemType Directory -Path $src -Force
    Copy-Item -LiteralPath 'Cargo.toml','Cargo.lock','crates','dist' -Destination $stage -Recurse
    foreach ($item in 'Cargo.toml','build.rs','icons','src','capabilities','permissions') {
        Copy-Item -LiteralPath (Join-Path 'src-tauri' $item) -Destination $src -Recurse
    }
    $config = Get-Content -Raw -LiteralPath 'src-tauri/tauri.conf.json' | ConvertFrom-Json
    $config.identifier = $id
    $config | ConvertTo-Json -Depth 30 | Set-Content -LiteralPath (Join-Path $src 'tauri.conf.json') -Encoding utf8
    Add-Content -LiteralPath (Join-Path $src 'Cargo.toml') -Value @'

[[bin]]
name = "windows-desktop-test"
path = "src/main.rs"
'@
    $manifest = Join-Path $stage 'Cargo.toml'
    $build = cargo build --locked --manifest-path $manifest --release -p application-proxy --bin windows-desktop-test --features tauri/custom-protocol --message-format=json-render-diagnostics
    if ($LASTEXITCODE -ne 0) { throw 'Test build failed' }
    $exe = ($build | ConvertFrom-Json | Where-Object { $_.executable -and $_.target.name -eq 'windows-desktop-test' }).executable
    if (!$exe -or !(Test-Path -LiteralPath $exe)) { throw 'Test binary missing' }
    Test-Window $false
    $initialStamp = (Get-Item -LiteralPath (Join-Path $cacheDir 'applications-v2.json')).LastWriteTimeUtc
    $savedHash = (Get-FileHash -LiteralPath $configFile).Hash
    Write-Output 'Windows WebView2: scan, multi-select, save, cancel close and exit OK'
    Test-Window $true
    if ((Get-FileHash -LiteralPath $configFile).Hash -ne $savedHash) { throw 'Configuration changed on restart' }
    Write-Output 'Windows WebView2: persisted selection, warm catalog, no listeners and exit OK'
} finally {
    foreach ($path in $created) {
        if (!(Test-Path -LiteralPath $path)) { continue }
        $resolved = (Resolve-Path -LiteralPath $path).Path
        if ($resolved -ne [IO.Path]::GetFullPath($path) -or (Split-Path -Leaf $resolved) -ne $id -or
            (Get-Item -LiteralPath $resolved).LinkType) { throw 'Unexpected test directory' }
        for ($try = 1; $try -le 10; $try++) {
            try { Remove-Item -LiteralPath $resolved -Recurse -Force; break }
            catch { if ($try -eq 10) { throw }; Start-Sleep -Milliseconds 300 }
        }
    }
}
