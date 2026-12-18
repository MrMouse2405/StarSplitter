The StarSplitter Rust companion is distributed under GPL-3.0-or-later.
See COPYING. The OBS plugin is a separate executable module with its own license.

The companion adapts the dark theme, tinting, playlist header, sidebar cards,
track table and classic player layout from [Sonora](https://github.com/sonorahq/sonora/tree/4b38bfb27f6020182d9330106e3cb6a18a580ad7)
by the Sonora contributors (GPL-3.0-or-later), in particular `crates/ui/src/theme.rs`
and `crates/views/src/{chrome/player_bar,chrome/sidebar_left,shared/hero,shared/tracks/mod}.rs`.
Modified for StarSplitter on 2026-12-18: adapted to crates.io GPUI, gpui-component,
Windows colors, paired audio files, OBS playlist state and live signal levels.
