# Package a previously built Windows x64 plugin. No CMake or Cargo invocation.
[CmdletBinding()]
param(
    [string]$BuildDir,
    [ValidateSet('RelWithDebInfo', 'Release')]
    [string]$Configuration = 'RelWithDebInfo',
    [string]$Iscc,
    [switch]$ZipOnly
)

$ErrorActionPreference = 'Stop'
$spec = Get-Content -Raw -LiteralPath "$PSScriptRoot\buildspec.json" | ConvertFrom-Json
$version = $spec.version
$name = "StarSplitter-$version-windows-x64"
$out = "$PSScriptRoot\dist"
if (!$BuildDir) {
    $BuildDir = @('cmake-build-msvc', 'build_x64') |
        ForEach-Object { Join-Path $PSScriptRoot $_ } |
        Where-Object { Test-Path "$_\rundir\$Configuration\starsplitter.dll" } |
        Select-Object -First 1
    if (!$BuildDir) { throw "Build the $Configuration starsplitter target first or specify -BuildDir." }
}
$run = Join-Path (Resolve-Path -LiteralPath $BuildDir).Path "rundir\$Configuration"
$dll = Get-Item -LiteralPath "$run\starsplitter.dll"
if ($dll.VersionInfo.ProductVersion -ne $version) {
    throw "Rebuild starsplitter.dll for version $version before packaging."
}
if (!$ZipOnly -and !$Iscc) {
    $Iscc = @(
        (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
    if (!$Iscc) { throw 'Install Inno Setup 6, specify -Iscc, or use -ZipOnly.' }
}

# Only ship known runtime files, even if an old build left other binaries in rundir.
$stage = Join-Path $out ([guid]::NewGuid().ToString())
$plugin = "$stage\starsplitter"
try {
    New-Item -ItemType Directory -Force -Path "$plugin\bin\64bit", "$plugin\data\app", "$plugin\data\locale" | Out-Null
    Copy-Item -LiteralPath $dll.FullName -Destination "$plugin\bin\64bit"
    Copy-Item -LiteralPath "$run\starsplitter\app\StarSplitter.exe" -Destination "$plugin\data\app"
    Copy-Item -LiteralPath "$run\starsplitter\locale\en-US.ini" -Destination "$plugin\data\locale"
    Copy-Item -LiteralPath "$PSScriptRoot\LICENSE" -Destination "$plugin\data"
    Copy-Item -LiteralPath "$PSScriptRoot\companion\COPYING", "$PSScriptRoot\companion\NOTICE.md" -Destination "$plugin\data\app"

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $zip = "$out\$name.zip"
    [IO.Compression.ZipFile]::CreateFromDirectory($stage, "$stage.zip")
    Move-Item -LiteralPath "$stage.zip" -Destination $zip -Force
    Write-Output $zip
    if (!$ZipOnly) {
        & $Iscc /Qp "/DPluginRoot=$plugin" "/DAppVersion=$version" "/O$out" "/F$name-setup" "$PSScriptRoot\installer\StarSplitter.iss"
        if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed with exit code $LASTEXITCODE." }
        Write-Output "$out\$name-setup.exe"
    }
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    if (Test-Path -LiteralPath "$stage.zip") { Remove-Item -LiteralPath "$stage.zip" -Force }
}
