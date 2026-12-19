param([switch]$Verify, [switch]$VerifyParent, [string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
$framework = 'C:/Windows/Microsoft.NET/Framework64/v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'
$winRt = Get-ChildItem 'C:/Windows/Microsoft.NET/assembly/GAC_MSIL/System.Runtime.WindowsRuntime' -Filter '*.dll' -Recurse |
    Select-Object -First 1 -ExpandProperty FullName
$metadata = Get-ChildItem 'C:/Windows/System32/WinMetadata' -Filter '*.winmd' |
    ForEach-Object { '/r:' + $_.FullName }
$facades = Get-ChildItem 'C:/Program Files (x86)/Reference Assemblies/Microsoft/Framework/.NETFramework/v4.5/Facades' -Filter '*.dll' |
    ForEach-Object { '/r:' + $_.FullName }
$wpf = 'WindowsBase.dll', 'PresentationCore.dll', 'PresentationFramework.dll', 'WindowsFormsIntegration.dll' |
    ForEach-Object { '/r:' + (Join-Path $framework ('WPF/' + $_)) }
$switches = '/nologo', '/utf8output', '/codepage:65001', '/r:System.Windows.Forms.dll', '/r:System.Drawing.dll'
$appReferences = '/r:System.Xaml.dll', '/r:Microsoft.VisualBasic.dll', '/r:System.Runtime.Serialization.dll',
    '/r:Microsoft.CSharp.dll', '/resource:server-public.txt,ServerIdentity', "/r:$winRt"
$appSources = 'Rules.cs', 'Program.cs', 'Dashboard.cs', 'Cover.cs', 'LessonSettings.cs', 'Camera.cs', 'VideoLesson.cs', 'Remote.cs'
Push-Location -LiteralPath $PSScriptRoot
try {
    if (-not $Verify -and -not $VerifyParent) {
        $assets = Join-Path $PSScriptRoot 'assets'
        $cli = Join-Path $PSScriptRoot 'target/cli210'
        $previousPath = $env:PATH
        Push-Location -LiteralPath (Join-Path $PSScriptRoot 'child-tauri')
        try {
            if (Test-Path -LiteralPath "$cli/cargo-tauri.exe") { $env:PATH = "$cli;$previousPath" }
            if ((cargo tauri --version) -ne 'tauri-cli 2.10.1') {
                throw 'Install the matching NSIS template toolchain: cargo install tauri-cli --version 2.10.1 --locked'
            }
            if (-not (Test-Path -LiteralPath 'node_modules/.bin/vite.cmd')) {
                npm ci --no-audit --no-fund
                if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' }
            }
            $version = (Get-Content -Raw -Encoding UTF8 src-tauri/tauri.conf.json | ConvertFrom-Json).version
            cargo tauri build --bundles nsis -- --locked
            if ($LASTEXITCODE -ne 0) { throw 'Tauri build failed' }
            $package = Get-Item -LiteralPath "src-tauri/target/release/bundle/nsis/PinyinBreak_${version}_x64-setup.exe"
            $hash = (Get-FileHash -LiteralPath $package.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            $meta = [ordered]@{
                version = $version
                notes = '家长后台支持实时查看孩子当前程序与运行中窗口列表并一键增删监测游戏；学习端支持后台检测新版直接显示「立即更新」按钮，以及「保存设置」后留在设置页无需重复输 PIN。'
                sha256 = $hash
                size = $package.Length
            }
            Copy-Item -LiteralPath $package.FullName -Destination "$assets/PinyinBreak-Setup.exe"
            [IO.File]::WriteAllText("$assets/release.json", ($meta | ConvertTo-Json) + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
            Write-Host "PinyinBreak $version SHA-256 $hash"
        } finally {
            $env:PATH = $previousPath
            Pop-Location
        }
        if ($OutputDirectory) {
            [void](New-Item -ItemType Directory -Path $OutputDirectory -Force)
            Copy-Item -LiteralPath "$assets/PinyinBreak-Setup.exe", "$assets/release.json" -Destination $OutputDirectory
        }
    } elseif ($VerifyParent) {
        & $compiler @switches /target:exe /platform:x64 /main:RemoteVerify /out:RemoteVerify.exe @appReferences @metadata @facades @wpf @appSources RemoteVerify.cs
        if ($LASTEXITCODE -ne 0) { throw 'Remote verification build failed.' }
        $previousPythonPath = $env:PYTHONPATH
        try {
            $env:PYTHONPATH = (Resolve-Path -LiteralPath '../parent-deps').Path
            python -X utf8 verify_parent.py
            if ($LASTEXITCODE -ne 0) { throw 'Remote verification failed.' }
        } finally {
            $env:PYTHONPATH = $previousPythonPath
        }
    } elseif ($Verify) {
        & $compiler @switches /target:exe /platform:x64 /main:Verify /out:Verify.exe @appReferences @metadata @facades @wpf @appSources Verify.cs
        if ($LASTEXITCODE -ne 0) { throw 'Verification build failed.' }
        python -X utf8 private_desktop.py
        if ($LASTEXITCODE -ne 0) { throw 'Verification failed.' }
    }
} finally {
    Pop-Location
}
