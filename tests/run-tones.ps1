param(
    [string]$ObsBin = "$env:ProgramFiles\obs-studio\bin\64bit",
    [string]$Build = "$PSScriptRoot\..\cmake-build-msvc\RelWithDebInfo",
    [switch]$Formats
)

$ErrorActionPreference = 'Stop'
$oldPath = $env:PATH
Push-Location $Build
try {
    $env:PATH = "$ObsBin;$oldPath"
    if ($Formats) {
        $ffmpeg = Get-ChildItem "$PSScriptRoot\..\.deps\obs-deps-*-x64\bin\ffmpeg.exe" | Select-Object -First 1
        if (!$ffmpeg) { throw "Missing FFmpeg from OBS build dependencies." }
        & $ffmpeg.FullName -hide_banner -loglevel error -y -f lavfi `
            -i 'aevalsrc=0.2*sin(2*PI*if(lt(t\,2)\,1100\,1540)*t):s=48000:d=3' `
            -ar 44100 -ac 1 -c:a aac test-aac.m4a -ac 2 -c:a alac test-lossless.m4a `
            -ac 2 -c:a aac test-line2.aac -ac 2 -c:a wmav2 test-line2.wma
        if ($LASTEXITCODE -ne 0) { throw "Could not generate format fixtures." }
    }
    & .\tone-test.exe $ObsBin
    if ($LASTEXITCODE -ne 0) { throw "Tone test failed: $LASTEXITCODE" }
} finally {
    $env:PATH = $oldPath
    Pop-Location
}
