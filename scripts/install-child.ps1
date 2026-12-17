param(
    [switch]$ResetPairing
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$installer = Join-Path $repoRoot 'assets\PinyinBreak-Setup.exe'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PinyinBreak'
$release = Get-Content -LiteralPath (Join-Path $repoRoot 'assets\release.json') -Raw -Encoding UTF8 | ConvertFrom-Json
if (-not $release.sha256 -or (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash -ne $release.sha256) {
    throw 'Installer SHA-256 mismatch'
}

# 保留旧版 state.json 清理开关，当前 XML 配对由家长在设置中管理。
if ($ResetPairing) {
    $dataDir = Join-Path $env:LOCALAPPDATA 'PinyinBreak'
    $stateFile = Join-Path $dataDir 'state.json'
    if (Test-Path $stateFile) {
        Write-Host "      Clearing old remote pairing token while keeping local settings..."
        $json = Get-Content -LiteralPath $stateFile -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($json.PSObject.Properties['remote_code']) { $json.remote_code = '' }
        if ($json.PSObject.Properties['remote_revision']) { $json.remote_revision = 0 }
        $json | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath $stateFile -Encoding UTF8
    }
}

# 由 NSIS 读取已安装目录，避免删除原有自启动项、用户选择的路径与升级依据。
$proc = Start-Process -FilePath $installer -ArgumentList '/S', '/R' -PassThru -WindowStyle Hidden
$proc.WaitForExit()
if ($proc.ExitCode -ne 0) {
    throw "Silent install failed with exit code $($proc.ExitCode)"
}
$installed = Get-ItemProperty -LiteralPath $uninstallKey
$installedExe = Join-Path $installed.InstallLocation.Trim('"') 'PinyinBreak.exe'
if ($installed.DisplayVersion -ne $release.version -or -not (Test-Path -LiteralPath $installedExe -PathType Leaf)) {
    throw "Installation verification failed: $installedExe"
}
Write-Host "Installed PinyinBreak $($release.version) at $installedExe"
