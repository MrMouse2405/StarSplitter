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
    pub lyrics: String,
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
    pub lists: Vec<Playlist>,
    pub devices: Vec<Device>,
    pub endpoint: String,
    #[serde(default)]
    pub removed: usize,
    pub live: Option<Track>,
}
#[derive(Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub active_list: String,
    pub active_set: String,
    pub playing: bool,
    pub autoplay: bool,
    pub loading: bool,
    pub position: u32,
    pub duration: u32,
    pub line1_frames: u32,
    pub line2_frames: u32,
    pub line1_peak: f32,
    pub line2_peak: f32,
    pub error: String,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Library(Library),
    State(State),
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
