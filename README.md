# StarSplitter

StarSplitter plays Line 1 through OBS and Line 2 through a Windows WASAPI
headphone device. Optional Lines 3–8 follow the same timeline on separate devices.

## Install, Update, or Uninstall

Close OBS Studio and run `StarSplitter-<version>-windows-x64-setup.exe`.
Setup installs the plugin and companion under
`%ProgramData%\obs-studio\plugins\starsplitter` for standard Windows x64 OBS
installations. No development tools are required. For a manual installation,
extract the ZIP directly into `%ProgramData%\obs-studio\plugins`.

**Update:** Close OBS and run the newer installer directly. It replaces the
installed files and preserves playlists and headphone settings.

**Uninstall:** Close OBS and remove **StarSplitter for OBS Studio** from
Windows **Settings → Apps → Installed apps**. This also deletes the uninstalling
user's `%APPDATA%\obs-studio\plugin_config\starsplitter\playlists.json`,
including the saved headphone selection. Audio and lyrics files are untouched.

## Use in OBS

1. Launch OBS Studio after installing StarSplitter.
2. In **Settings → Audio**, disable Desktop Audio devices capturing the
   headphones or route them elsewhere. Check Audio Output Capture sources
   too. Keep the microphone as a separate input.
3. In the live scene choose **Sources → + → StarSplitter Line 1**.
   Use one active instance. In Advanced Audio Properties select the desired
   recording tracks. The plugin turns monitoring off for this source.
4. Open **Tools → StarSplitter**. The Rust companion is a separate window.
   Open **Settings** in StarSplitter and choose your headphones for **Output 1**.
   Click **New Set**, name the set and choose different files for Line 1 and
   Line 2. These are the two default lines. To use Line 3, click **Add Line**,
   assign a separate device to **Output 2** and choose
   a third file. Keep all device outputs out of OBS Desktop Audio.
5. Click a set to load it silently. Check the title and **Queued** status in the
   bottom bar, then press **Play**. The bottom transport controls the loaded
   set even while you browse another playlist. Pause before changing output devices.

## Lyrics

In **New Set** or **Edit Set**, choose an optional UTF-8 `.lrc` or `.elrc`
file. Click **Lyrics** to follow the loaded set in a right-hand panel while
keeping the playlist or balancer visible. Standard
LRC centers the current line; Enhanced LRC highlights the current word using
the Material 3 primary color. Timing follows OBS through pauses and seeks.
The `[offset:+100]` tag moves lyrics 100 ms earlier.

## Playlist Info

**Sets Masterlist** contains every set. Existing playlists populate it on
upgrade. Select a playlist, then use **Add from Masterlist** or the **+** on
a masterlist row. In narrow windows, open **Playlists** to switch lists.
**Add Line** adds another audio line across the
library, up to eight lines total. Pause first, then use **Settings** to assign
its output and **Edit Set** to choose a file for any set that needs it.
Empty lines are skipped. The minus button beside **Add Line** removes the last added
line once its files are cleared. **New Set** creates a set
in the selected playlist and the masterlist. Editing a set updates its files and name everywhere.
Removing it from a regular playlist only removes that membership. Removing it
from the masterlist removes it everywhere. Search filters the displayed sets
by name or filename without changing playback order.

**Length** is the duration of the shortest assigned file. The header shows the
whole playlist's runtime, excluding loading gaps. StarSplitter reads file
metadata in the background and uses OBS's decoded duration for the loaded
set. A dash means the length is unknown; the total appears when all lengths
are available.

## Playlist Audio Balancer

Each set has a card with a gain slider for each assigned file. Click line
buttons to filter or **All Lines** to show everything. Gain changes apply
immediately to this playlist only, from −36 to +12 dB. **Reset** returns
one line to 0 dB. The original audio files are never modified.

Pause and choose **Analyze** for one set or **Analyze All** for the selected
lines across the playlist. Neither changes gain. Graphs show 48 equal time
intervals and update with gain. Teal and green indicate lower peaks, yellow
and orange indicate peaks at or above −9 and −3 dBFS, and red indicates
clipping above 0 dBFS. **Auto-Balance Set** adjusts
only the visible lines of one set. **Auto-Balance Playlist** applies those
lines across the playlist after confirmation. Both target −18 dB RMS with
a −1 dB sample-peak ceiling. Gains and measured peaks save automatically.
Graphs are shared by file and discarded when its size or modification time changes.

**Test** plays one file from the start with its current gain. **Loudest** and
**Quietest** preview three seconds, skipping silent passages when possible.
**Test on** defaults to Line 2 (headphones). Select another configured device
line to redirect all three previews. Tests never use Line 1 as a destination
or change normal playback routing. The active button changes to **Stop**.
Adjust the highlighted line’s gain while listening. The bottom bar shows
the test output meter and controls the preview: pause, resume, seek, skip
10 seconds or stop. Stopping restores the queued set and playback position.

## Playlists

Use **New Playlist** to create a named list. The selected playlist has
rename and delete controls at the top. Right-clicking a playlist or opening
its vertical three-dot menu also offers these actions. Each set stores
file paths, not copies of the audio. Drag a set by its dotted handle or title
to another row to reorder it. The highlighted edge shows its new position.
Drag near the top or bottom to scroll. This also works in the Masterlist and
Audio Balancer. The current set keeps playing. **Move Up** and **Move Down**
are available in the set menu. By default, OBS queues the next set at 0:00 and waits
for **Play**. Enable **Autoplay** beside **Lyrics** to play the next set
automatically. This setting lasts until
OBS exits, even if you close the companion. Playback stops after the last set.
Previous and Next keep playing when used during playback and queue silently
when paused. Use **⋮ → Play from Start** to switch directly to a set.
While playing, ordinary row clicks and double-clicks cannot switch sets,
and OBS blocks edits or deletion of the live set.

If an assigned audio file is moved or deleted, StarSplitter removes the set from
all playlists and shows a **Missing Track Files** warning. Restoring the
file does not restore the set. Use **New Set** to add it again. A set already
playing continues from memory.

Closing the window leaves the player running in OBS. Open **Tools → StarSplitter**
again to restore the live position and controls. Closing OBS shuts down the
companion. Playlists and the selected device are saved in `playlists.json`
in the plugin's OBS configuration folder. OBS restarts with playback stopped.

Use files aligned to the same starting point. The plugin does not detect
different intros or correct hardware latency. Miniaudio decodes WAV, MP3 and FLAC.
Windows Media Foundation decodes unprotected M4A (AAC or Apple Lossless),
AAC and WMA using installed Windows codecs. No external player is required.
Both paths produce 48 kHz stereo floats in memory (about 44 MiB per minute
for the pair). Lossy encoders can add leading or trailing padding; use matched
WAV or FLAC exports when exact musical alignment matters.
Each file can be up to 20 minutes. Playback ends at the shortest file.
The set editor shows file durations from metadata down to milliseconds.
If decoded lengths differ by more than 100 ms, a temporary notification
identifies which line ends first and how much longer the longest file is.
Hover to keep a notification open or dismiss it with the close button. The meters
show the active set's signal levels before OBS mixer and headphone volume adjustments.

The plugin checks standard WASAPI output captures before playback and every
100 ms during playback, including Windows' default endpoint. Muted Desktop
Audio is allowed. Unmuting a matching capture stops playback at the next check.
Keep routing fixed during recording:
third-party virtual mixers, app capture of OBS, and mic bleed can still
recapture Line 2. Verify your real setup with a short recording first.

## How playback works

- `src/plugin-main.cpp` registers the OBS audio source and starts the controller.
- `src/controller.cpp` owns the player, playlists, Tools menu action and a
  user-only named pipe. It enumerates WASAPI endpoints, starts the asynchronous
  decode, checks routing and holds the source reference while the device is open.
- `companion/` is a Rust GPUI app using `gpui-component`, with UI adapted from
  [Sonora](https://github.com/sonorahq/sonora) (see [credits](companion/NOTICE.md)).
  Its dark theme follows [Material 3](https://developer.android.com/develop/ui/compose/designsystems/material3)
  color, shape and typography roles using the baseline dark palette and Segoe UI.
  It reads embedded artwork locally and receives the library on connection and
  playback snapshots every 100 ms. The pipe carries newline-delimited UTF-8
  JSON commands and state; audio stays in the plugin.
- `src/playback.cpp` reads both buffers from one frame index. The device
  callback sends Line 1 to `obs_source_output_audio()` and copies
  only Line 2 into Output 1. Additional lines follow the primary cursor
  on separate WASAPI devices. Each stereo frame has two floats.
  The cursor advances once per block. Pause closes the device before changing
  the cursor; seeking during playback reopens it at the new position.

## Tone test

Build `tone-test` in RelWithDebInfo, then run `.\tests\run-tones.ps1`.
For another build directory pass `-Build .\build_x64\RelWithDebInfo`.
The test uses the installed OBS runtime, enumerates WASAPI devices and drives
the playback callback with an in-memory headphone buffer. It checks both
channels on all six pre-encoder OBS mixes and tests playlist persistence,
reordering and reconnecting to the same position over the named pipe.
Run `.\tests\companion.ps1` to launch the GPUI app against a test pipe,
invoke Pause and verify the window exits on disconnection.
Use `.\tests\run-tones.ps1 -Formats` to also generate and check M4A, AAC
and WMA fixtures using FFmpeg from the OBS build dependencies.

For a hardware test, select `test-line1.wav` and `test-line2.wav`
from the build's `RelWithDebInfo` folder. Start with low headphone volume.
In OBS advanced output mode enable all six recording tracks for an MKV,
route Line 1 to all six and mute other inputs for this test.
Record the start, pause, seek past 2 seconds, and resume. Check each track
individually: 440 → 660 Hz belongs in the recording, 1100 → 1540 Hz only
in the headphones. Restore your normal routing afterward.

## Windows x64

Install CMake 3.28+, stable Rust for `x86_64-pc-windows-msvc` (via rustup)
and Visual Studio 2022 Build Tools with **Desktop development with C++**,
including MSVC v143 and the Windows SDK with `fxc.exe`.
In CLion, open the project
root and enable the `windows-x64` CMake preset, or run:

```powershell
cmake --preset windows-x64
cmake --build --preset windows-x64
```

The first configure downloads the OBS sources and dependencies pinned in
`buildspec.json`. CMake builds the companion with Cargo from PATH or
`%USERPROFILE%\.cargo\bin`. The build stages the DLL, locale files and
`starsplitter/app/StarSplitter.exe` in `build_x64/rundir/RelWithDebInfo/`.
The companion requires no .NET runtime. The `windows-2026` preset uses VS
2026 and `cmake-build-msvc` instead of `build_x64`. Use `.\dev.ps1` to
launch OBS with this development build before installing the plugin.

## Package for Windows

After building, install Inno Setup 6 (`winget install -e --id JRSoftware.InnoSetup`)
and run `.\package.ps1`. It creates the versioned installer and runtime ZIP
under `dist/`. Use `-ZipOnly` to skip Inno Setup. The script looks first in
`cmake-build-msvc`, then `build_x64`. Use `-BuildDir build_x64` to select a
specific build tree or `-Configuration Release` for a Release build.
Set the version in `buildspec.json` before rebuilding. Keep the Inno Setup
`AppId` stable across releases.

The CMake helpers and presets are based on the
[official OBS plugin template](https://github.com/obsproject/obs-plugintemplate/tree/3e7d7ac3b5342cd7d9b88890b9c70b472d1520fc).
