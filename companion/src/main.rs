#![windows_subsystem = "windows"]
mod editor;
mod lyrics;
mod media;
mod pipe;
mod view;

use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode, WindowExt,
    input::{InputEvent, InputState},
    notification::Notification,
    slider::{SliderEvent, SliderState},
};
use pipe::{Commands, Event, Library, Playlist, State, Track};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Arc, time::Duration};

struct Player {
    tx: Commands,
    library: Library,
    state: State,
    list: String,
    search: Entity<InputState>,
    seek: Entity<SliderState>,
    metadata: HashMap<String, media::Metadata>,
    levels: [[f32; 24]; 2],
    first: bool,
    queue_open: Option<bool>,
    sidebar_open: bool,
    seek_task: Option<Task<()>>,
    lyrics_open: bool,
    lyrics_source: (String, String),
    sheet: Result<lyrics::Sheet, &'static str>,
    snapshot_time: std::time::Instant,
}

fn clock(frames: u32) -> String {
    let seconds = frames / 48000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

impl Player {
    fn new(
        tx: Commands,
        inbox: async_channel::Receiver<Event>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search Sets"));
        cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        let seek = cx.new(|_| SliderState::new().max(1.).step(0.0001));
        cx.subscribe(&seek, |this, _, SliderEvent::Change(value), cx| {
            if this.state.duration == 0 {
                return;
            }
            let frame = (value.start() * this.state.duration as f32).round() as u32;
            let cmd = json!({"op":"seek","id":this.state.active_set,"frame":frame});
            // Coalesce drag events: the audio engine reopens WASAPI on seek.
            this.seek_task = Some(cx.spawn(async move |this, cx| {
                Timer::after(std::time::Duration::from_millis(90)).await;
                let _ = this.update(cx, |this, _| {
                    this.send(cmd);
                    this.seek_task = None;
                });
            }));
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = inbox.recv().await {
                if this
                    .update_in(cx, |this, w, cx| this.receive(event, w, cx))
                    .is_err()
                {
                    return;
                }
            }
            let _ = cx.update(|_, cx| cx.quit());
        })
        .detach();
        Self {
            tx,
            search,
            seek,
            library: Library::default(),
            state: State::default(),
            list: String::new(),
            metadata: HashMap::new(),
            levels: [[0.; 24]; 2],
            first: true,
            queue_open: None,
            sidebar_open: true,
            seek_task: None,
            lyrics_open: false,
            lyrics_source: Default::default(),
            sheet: Err("Select a set to see its lyrics."),
            snapshot_time: std::time::Instant::now(),
        }
    }
    fn send(&self, cmd: Value) {
        let _ = self.tx.send(cmd);
    }
    fn current(&self) -> Option<&Playlist> {
        self.library.lists.iter().find(|l| l.id == self.list)
    }
    fn active(&self) -> Option<&Playlist> {
        self.library
            .lists
            .iter()
            .find(|l| l.id == self.state.active_list)
    }
    fn play_cmd(list: &str, id: &str) -> Value {
        json!({"op":"select","playlist":list,"id":id,"play":true})
    }
    fn cue(&self, list: &str, id: &str) {
        if !self.state.playing
            && !self.state.loading
            && (id != self.state.active_set || self.state.duration == 0)
        {
            self.send(json!({"op":"select","playlist":list,"id":id,"play":false}));
        }
    }
    fn sync_lyrics(&mut self, cx: &mut Context<Self>) {
        let track = self
            .active()
            .and_then(|l| l.sets.iter().find(|t| t.id == self.state.active_set))
            .or_else(|| {
                self.library
                    .live
                    .as_ref()
                    .filter(|t| t.id == self.state.active_set)
            });
        let path = track.map_or("", |t| t.lyrics.as_str());
        if self.lyrics_source.0 == self.state.active_set && self.lyrics_source.1 == path {
            return;
        }
        let key = (self.state.active_set.clone(), path.to_owned());
        self.lyrics_source = key.clone();
        if key.1.is_empty() {
            self.sheet = Err(if key.0.is_empty() {
                "Select a set to see its lyrics."
            } else {
                "Attach an LRC file in Edit Set to see lyrics."
            });
            return;
        }
        self.sheet = Err("Loading lyrics…");
        cx.spawn(async move |this, cx| {
            let path = key.1.clone();
            let sheet = cx
                .background_executor()
                .spawn(async move { lyrics::Sheet::load(&path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.lyrics_source == key {
                    this.sheet = sheet;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn toggle(&self) {
        if self.state.loading {
            return;
        }
        if self.state.playing {
            self.send(json!({"op":"pause"}))
        } else if self.state.duration > 0 {
            self.send(json!({"op":"play","id":self.state.active_set}))
        } else if !self.state.active_set.is_empty() {
            self.send(Self::play_cmd(
                &self.state.active_list,
                &self.state.active_set,
            ))
        } else if let Some(list) = self.current() {
            if let Some(t) = list.sets.first() {
                self.send(Self::play_cmd(&list.id, &t.id))
            }
        }
    }
    fn image(&self, t: &Track) -> Option<Arc<Image>> {
        [&t.line2, &t.line1]
            .into_iter()
            .find_map(|path| self.metadata.get(path)?.cover.clone())
    }
    fn length(&self, t: &Track) -> Option<Duration> {
        if t.id == self.state.active_set && self.state.duration > 0 {
            return Some(Duration::from_secs_f64(self.state.duration as f64 / 48000.));
        }
        let a = self.metadata.get(&t.line1)?.duration?;
        let b = self.metadata.get(&t.line2)?.duration?;
        Some(a.min(b))
    }
    fn receive(&mut self, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Activate => {
                w.activate_window();
                cx.activate(true);
            }
            Event::Library(data) => {
                let removed = data.removed;
                if removed > 0 {
                    let message = if removed == 1 {
                        "One set was removed because an audio file was moved or deleted.".to_owned()
                    } else {
                        format!(
                            "{removed} sets were removed because audio files were moved or deleted."
                        )
                    };
                    w.push_notification(
                        Notification::warning(message).title("Missing Track Files"),
                        cx,
                    );
                }
                if data.lists.len() > self.library.lists.len() && !self.library.lists.is_empty() {
                    self.list = data.lists.last().unwrap().id.clone();
                    self.search.update(cx, |s, cx| s.set_value("", w, cx));
                }
                self.library = data;
                self.sync_lyrics(cx);
                if self.current().is_none() {
                    self.list = self
                        .library
                        .lists
                        .first()
                        .map(|l| l.id.clone())
                        .unwrap_or_default();
                }
                let paths = self
                    .library
                    .lists
                    .iter()
                    .flat_map(|l| &l.sets)
                    .flat_map(|t| [t.line2.clone(), t.line1.clone()])
                    .collect::<std::collections::HashSet<_>>();
                self.metadata.retain(|key, _| paths.contains(key));
                let pending = paths
                    .into_iter()
                    .filter(|key| !self.metadata.contains_key(key))
                    .collect::<Vec<_>>();
                for key in &pending {
                    self.metadata
                        .insert(key.clone(), media::Metadata::default());
                }
                cx.spawn(async move |this, cx| {
                    for key in pending {
                        let path = key.clone();
                        let metadata = cx
                            .background_executor()
                            .spawn(async move { media::read(&path) })
                            .await;
                        if this
                            .update(cx, |this, cx| {
                                if let Some(entry) = this.metadata.get_mut(&key) {
                                    *entry = metadata;
                                    cx.notify()
                                }
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
            }
            Event::State(next) => {
                if !self.first && !next.playing && next == self.state {
                    return;
                }
                if self.first && !next.active_list.is_empty() {
                    self.list = next.active_list.clone()
                }
                self.first = false;
                let changed = next.active_set != self.state.active_set;
                if changed {
                    self.levels = [[0.; 24]; 2];
                    self.seek_task = None
                }
                if !next.error.is_empty() && (changed || self.state.error != next.error) {
                    w.push_notification(Notification::error(next.error.clone()), cx)
                }
                if next.duration > 0
                    && next.line1_frames != next.line2_frames
                    && (changed
                        || next.line1_frames != self.state.line1_frames
                        || next.line2_frames != self.state.line2_frames)
                {
                    let line = if next.line1_frames < next.line2_frames {
                        1
                    } else {
                        2
                    };
                    w.push_notification(
                        Notification::warning(format!(
                            "Playback ends with Line {line} at {}.",
                            clock(next.duration)
                        ))
                        .title("Different File Lengths"),
                        cx,
                    )
                }
                if self.seek_task.is_none() {
                    self.seek.update(cx, |slider, cx| {
                        slider.set_value(next.position as f32 / next.duration.max(1) as f32, w, cx)
                    });
                }
                if !next.playing {
                    self.levels = [[0.; 24]; 2];
                }
                for (history, peak) in self
                    .levels
                    .iter_mut()
                    .zip([next.line1_peak, next.line2_peak])
                {
                    history.rotate_left(1);
                    history[23] = if next.playing {
                        (1. + peak.log10() / 3.).clamp(0., 1.)
                    } else {
                        0.
                    };
                }
                self.snapshot_time = std::time::Instant::now();
                self.state = next;
                if changed {
                    self.sync_lyrics(cx);
                }
            }
        }
        cx.notify();
    }
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_default();
    let Ok((tx, inbox)) = pipe::connect(&name) else {
        rfd::MessageDialog::new()
            .set_title("StarSplitter")
            .set_description("Open StarSplitter from the Tools menu in OBS Studio.")
            .show();
        return;
    };
    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            let theme = Theme::global_mut(cx);
            theme.font_family = "Segoe UI".into();
            let colors = &mut theme.colors;
            colors.background = rgb(0x0b0b0b).into();
            colors.foreground = rgb(0xfafafa).into();
            colors.popover = rgb(0x141414).into();
            colors.border = rgba(0x50505066).into();
            colors.secondary = rgb(0x171717).into();
            colors.muted = rgb(0x262626).into();
            colors.accent = rgb(0x292929).into();
            colors.primary = rgb(0xfafafa).into();
            use windows::UI::ViewManagement::{UIColorType, UISettings};
            if let Ok(c) =
                UISettings::new().and_then(|s| s.GetColorValue(UIColorType::AccentLight2))
            {
                colors.primary = rgb(u32::from_be_bytes([0, c.R, c.G, c.B])).into();
            }
            colors.primary_hover = colors.primary.opacity(0.9);
            colors.primary_active = colors.primary.opacity(0.8);
            colors.primary_foreground = black();
            colors.slider_bar = colors.primary;
            colors.slider_thumb = colors.primary;
            cx.on_window_closed(|cx| cx.quit()).detach();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1120.), px(710.)),
                    cx,
                ))),
                window_min_size: Some(size(px(720.), px(460.))),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                window.set_window_title("StarSplitter");
                let view = cx.new(|cx| Player::new(tx, inbox, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .expect("StarSplitter window");
        });
}
