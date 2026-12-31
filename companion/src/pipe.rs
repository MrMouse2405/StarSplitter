use serde::Deserialize;
use serde_json::Value;
use std::{
    fs::OpenOptions,
    io::{self, BufRead, BufReader, Write},
    sync::mpsc,
    thread,
};

#[derive(Clone, Deserialize, Default)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub line1: String,
    pub line2: String,
    #[serde(default)]
    pub extra: Vec<String>,
    #[serde(default)]
    pub gains: Vec<f32>,
    #[serde(default)]
    pub lyrics: String,
}
impl Track {
    pub fn paths(&self) -> impl Iterator<Item = &String> {
        [&self.line1, &self.line2].into_iter().chain(&self.extra)
    }
}
#[derive(Clone, Deserialize, Default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub sets: Vec<Track>,
}
#[derive(Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}
#[derive(Deserialize, Default)]
pub struct Library {
    pub graphs: Option<std::collections::HashMap<String, Vec<f32>>>,
    pub lists: Vec<Playlist>,
    pub devices: Vec<Device>,
    pub endpoint: String,
    #[serde(default)]
    pub outputs: Vec<String>,
    #[serde(default, rename = "maxLines")]
    pub max_lines: usize,
    #[serde(default)]
    pub removed: usize,
    pub live: Option<Track>,
}
#[derive(Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct BalanceJob {
    pub mode: String,
    pub playlist: String,
    pub id: String,
    pub line: usize,
    pub output: usize,
    pub position: u32,
    pub duration: u32,
    pub paused: bool,
    pub peak: f32,
}
impl BalanceJob {
    pub fn preview(&self) -> bool {
        matches!(self.mode.as_str(), "test" | "loud" | "quiet")
    }
    pub fn control(&self, op: &str, frame: u32) -> Value {
        serde_json::json!({"op":op,"playlist":self.playlist,"id":self.id,"line":self.line,"frame":frame})
    }
}
#[derive(Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub active_list: String,
    pub active_set: String,
    pub playing: bool,
    pub autoplay: bool,
    pub balance: String,
    pub balance_job: BalanceJob,
    pub loading: bool,
    pub position: u32,
    pub duration: u32,
    pub line1_frames: u32,
    pub line2_frames: u32,
    pub extra_frames: Vec<u32>,
    pub line1_peak: f32,
    pub line2_peak: f32,
    pub extra_peaks: Vec<f32>,
    pub error: String,
}

impl State {
    pub fn length_mismatch(&self) -> Option<(usize, u32)> {
        // MP3/AAC padding and resampling can add a few frames to matched exports.
        const TOLERANCE: u32 = 48_000 / 10;
        let lengths = [self.line1_frames, self.line2_frames]
            .into_iter()
            .chain(self.extra_frames.iter().copied());
        let longest = lengths.clone().max()?;
        let difference = longest.saturating_sub(self.duration);
        let first = lengths
            .enumerate()
            .find(|(_, frames)| *frames == self.duration)?
            .0;
        (difference > TOLERANCE).then_some((first + 1, difference))
    }
}
#[cfg(test)]
mod tests {
    use super::State;

    #[test]
    fn ignore_codec_padding_but_report_a_short_optional_line() {
        let mut state = State {
            line1_frames: 144000,
            line2_frames: 146006,
            duration: 144000,
            extra_frames: vec![0, 145408],
            ..Default::default()
        };
        assert_eq!(state.length_mismatch(), None);
        state.extra_frames[1] = 120000;
        state.duration = 120000;
        assert_eq!(state.length_mismatch(), Some((4, 26006)));
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Balanced,
    Library(Library),
    State(State),
    Analysis {
        id: String,
        line: usize,
        peaks: Vec<f32>,
    },
    Activate,
}

pub type Commands = mpsc::Sender<Value>;
pub fn connect(name: &str) -> io::Result<(Commands, async_channel::Receiver<Event>)> {
    if !name.starts_with("StarSplitter-") || name.contains(['\\', '/']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!(r"\\.\pipe\{name}"))?;
    let mut writer = file.try_clone()?;
    let (tx, rx) = mpsc::channel::<Value>();
    let (events, inbox) = async_channel::bounded(32);
    thread::spawn(move || {
        for command in rx {
            let mut bytes = command.to_string().into_bytes();
            bytes.push(b'\n');
            if writer.write_all(&bytes).is_err() {
                break;
            }
        }
    });
    thread::spawn(move || {
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if let Ok(event) = serde_json::from_str(&line) {
                if events.send_blocking(event).is_err() {
                    break;
                }
            }
        }
    });
    Ok((tx, inbox))
}
