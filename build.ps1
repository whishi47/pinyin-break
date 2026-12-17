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
        if (-not $OutputDirectory) { $OutputDirectory = Join-Path $PSScriptRoot 'target/release' }
        cargo build --locked --release
        if ($LASTEXITCODE -ne 0) { throw 'Rust child build failed.' }
        [void](New-Item -ItemType Directory -Path $OutputDirectory -Force)
        $installer = Join-Path $OutputDirectory 'PinyinBreak-Rust-Setup.exe'
        & $compiler @switches /target:winexe /platform:x64 /optimize+ /win32icon:PinyinBreak.ico /resource:target/release/PinyinBreak.exe,PinyinBreak.exe "/out:$installer" /r:Microsoft.CSharp.dll Setup.cs
        if ($LASTEXITCODE -ne 0) { throw 'Installer build failed.' }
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
