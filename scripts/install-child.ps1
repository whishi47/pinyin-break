param(
    [switch]$ResetPairing
)

$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$installer = Join-Path $repoRoot 'assets\PinyinBreak-Setup.exe'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\PinyinBreak'
$startMenuDir = [Environment]::GetFolderPath('Programs')
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PinyinBreak'

if (-not (Test-Path $installer)) {
    throw "Installer not found: $installer"
}

Write-Host "[1/4] Stopping any running old PinyinBreak processes..."
Get-Process -Name 'PinyinBreak' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 800

Write-Host "[2/4] Removing old installation files, shortcuts, and uninstall registry..."
if (Test-Path $installDir) {
    Remove-Item -LiteralPath $installDir -Recurse -Force -ErrorAction SilentlyContinue
}
foreach ($lnk in @('学习休息站.lnk', '拼音休息站.lnk')) {
    $p = Join-Path $startMenuDir $lnk
    if (Test-Path $p) { Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue }
}
Remove-ItemProperty -Path $runKey -Name 'PinyinBreak' -ErrorAction SilentlyContinue
if (Test-Path $uninstallKey) {
    Remove-Item -Path $uninstallKey -Recurse -Force -ErrorAction SilentlyContinue
}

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

Write-Host "[3/4] Installing new PinyinBreak silently from $installer..."
$proc = Start-Process -FilePath $installer -ArgumentList '/silent' -Wait -PassThru
if ($proc.ExitCode -ne 0) {
    throw "Silent install failed with exit code $($proc.ExitCode)"
}

Write-Host "[4/4] Verifying installed binary..."
$installedExe = Join-Path $installDir 'PinyinBreak.exe'
if (-not (Test-Path $installedExe)) {
    throw "Installation verification failed: $installedExe does not exist."
}
$info = Get-Item -LiteralPath $installedExe
Write-Host "Installed successfully: $($info.FullName) ($($info.Length) bytes)"
Write-Host "Done! The new PinyinBreak settings window has been launched for pairing."
