$plugin = "$PWD\cmake-build-msvc\rundir\RelWithDebInfo"
$env:OBS_LEGACY_PLUGINS_PATH = $plugin
$env:OBS_LEGACY_PLUGINS_DATA_PATH = $plugin

$obs = "C:\Program Files\obs-studio\bin\64bit"
Start-Process "$obs\obs64.exe" -WorkingDirectory $obs