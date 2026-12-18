# Exercise the installer and uninstaller without touching OBS or the real profile.
param([string]$Iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe")
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (Get-Content "$root\buildspec.json" -Raw | ConvertFrom-Json).version
$test = Join-Path ([IO.Path]::GetTempPath()) "StarSplitter-$([guid]::NewGuid())"
$profileDir = "$test\profile\starsplitter"
$settings = "$profileDir\playlists.json"
$plugin = "$test\plugin"

function RunSetup($file) {
    $p = Start-Process $file -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -PassThru -Wait
    if ($p.ExitCode) { throw "$file exited with $($p.ExitCode)" }
}

try {
    Expand-Archive "$root\dist\StarSplitter-$version-windows-x64.zip" "$test\source"
    $source = "$test\source\starsplitter"
    $expected = @('bin\64bit\starsplitter.dll', 'data\app\StarSplitter.exe', 'data\app\COPYING',
                  'data\app\NOTICE.md', 'data\LICENSE', 'data\locale\en-US.ini')
    if (@(Get-ChildItem $source -Recurse -File).Count -ne $expected.Count) { throw 'Unexpected ZIP contents' }
    foreach ($v in @('0.0.0', $version)) {
        & $Iscc /Q "/DTestRoot=$test" "/DPluginRoot=$source" "/DAppVersion=$v" "/O$test" "/Fsetup-$v" "$root\installer\StarSplitter.iss"
        if ($LASTEXITCODE) { throw 'Test installer compilation failed' }
        RunSetup "$test\setup-$v.exe"
        foreach ($path in $expected) {
            if ((Get-FileHash "$plugin\$path").Hash -ne (Get-FileHash "$source\$path").Hash) {
                throw "Installed file mismatch: $path"
            }
        }
        if ($v -eq '0.0.0') {
            New-Item -ItemType Directory -Path $profileDir -Force | Out-Null
            Set-Content $settings '{"lists":[],"endpoint":"test"}'
            $before = (Get-FileHash $settings).Hash
            Set-Content "$profileDir\keep.txt" 'unrelated file'
            Set-Content "$plugin\data\locale\en-US.ini" 'old version'
        }
    }
    if ((Get-FileHash $settings).Hash -ne $before) { throw 'Upgrade changed settings' }
    RunSetup "$plugin\uninstall\unins000.exe"
    if ((Test-Path $settings) -or !(Test-Path "$profileDir\keep.txt")) { throw 'Incorrect profile cleanup' }
    foreach ($path in $expected) {
        if (Test-Path "$plugin\$path") { throw "Uninstall left $path" }
    }
    'Runtime ZIP, install, in-place upgrade, settings preservation and uninstall passed.'
} finally {
    if (Test-Path $test) { Remove-Item $test -Recurse -Force }
}
