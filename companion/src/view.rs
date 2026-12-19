//! Sonora desktop layout adapted for StarSplitter. See ../NOTICE.md.
use super::*;
use gpui::prelude::*;
use gpui_component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem as Item},
    slider::Slider,
    v_flex,
};

const MUTED: u32 = 0x9b9b9f;
fn wash(base: Hsla, tint: Hsla, strength: f32) -> Hsla {
    Hsla {
        h: tint.h,
        s: (base.s + tint.s * strength).min(0.5),
        l: base.l,
        a: base.a,
    }
}
fn count_label(n: usize) -> String {
    if n == 1 {
        "1 Audio Set".into()
    } else {
        format!("{n} Audio Sets")
    }
}
const PLAY: &str = "\u{E768}";
const PAUSE: &str = "\u{E769}";
fn glyph(text: &'static str) -> Div {
    div()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(16.))
        .child(text)
}
fn more() -> Button {
    Button::new("actions")
        .ghost()
        .small()
        .icon(IconName::EllipsisVertical)
        .tooltip("More Actions")
}
fn cell(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().child(text.into())
}
fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}
fn action(name: &'static str, tx: &Commands, cmd: Value) -> Item {
    let tx = tx.clone();
    Item::new(name).on_click(move |_, _, _| {
        let _ = tx.send(cmd.clone());
    })
}
fn playlist_menu(menu: PopupMenu, tx: &Commands, id: &str, name: &str, only: bool) -> PopupMenu {
    let (tx, id, name) = (tx.clone(), id.to_owned(), name.to_owned());
    let edit = Item::new("Rename Playlist").on_click({
        let (tx, id, name) = (tx.clone(), id.clone(), name.clone());
        move |_, w, cx| editor::edit(tx.clone(), id.clone(), name.clone(), None, w, cx)
    });
    menu.item(edit)
        .separator()
        .item(
            Item::new("Delete Playlist")
                .disabled(only)
                .on_click(move |_, w, cx| {
                    editor::remove(tx.clone(), id.clone(), None, name.clone(), w, cx)
                }),
        )
}
fn track_menu(
    menu: PopupMenu,
    tx: &Commands,
    list: &str,
    t: &Track,
    index: usize,
    count: usize,
) -> PopupMenu {
    let edit = Item::new("Edit Set").on_click({
        let (tx, list, t) = (tx.clone(), list.to_owned(), t.clone());
        move |_, w, cx| {
            editor::edit(
                tx.clone(),
                list.clone(),
                t.name.clone(),
                Some(t.clone()),
                w,
                cx,
            )
        }
    });
    let remove = Item::new("Remove from Playlist").on_click({
        let (tx, list, t) = (tx.clone(), list.to_owned(), t.clone());
        move |_, w, cx| {
            editor::remove(
                tx.clone(),
                list.clone(),
                Some(t.id.clone()),
                t.name.clone(),
                w,
                cx,
            )
        }
    });
    let shift = |delta: i32| json!({"op":"move","playlist":list,"id":t.id,"delta":delta});
    menu.item(action("Play from Start", tx, Player::play_cmd(list, &t.id)))
        .item(edit)
        .separator()
        .item(action("Move Up", tx, shift(-1)).disabled(index == 0))
        .item(action("Move Down", tx, shift(1)).disabled(index + 1 == count))
        .separator()
        .item(remove)
}

impl Player {
    fn playback_label(&self) -> &'static str {
        let state = &self.state;
        if state.playing {
            "Playing"
        } else if state.loading {
            "Loading…"
        } else if state.active_set.is_empty() {
            "Not Loaded"
        } else if state.duration == 0 {
            "Unavailable"
        } else if state.position >= state.duration {
            "Finished"
        } else if state.position > 0 {
            "Paused"
        } else {
            "Queued"
        }
    }

    fn lyrics_panel(&self, compact: bool, w: &Window, cx: &App) -> Div {
        let mut panel = v_flex()
            .size_full()
            .overflow_hidden()
            .px(px(if compact { 24. } else { 44. }))
            .justify_center();
        let sheet = match &self.sheet {
            Ok(sheet) => sheet,
            Err(message) => return panel.child(caption(*message).text_size(px(16.)).text_center()),
        };
        // Interpolate at display refresh rate, but never drift beyond one OBS update.
        let extra = if self.state.playing {
            w.request_animation_frame();
            self.snapshot_time.elapsed().as_millis().min(100) as i64
        } else {
            0
        };
        let elapsed =
            (i64::from(self.state.position) / 48 + extra).min(i64::from(self.state.duration) / 48);
        let (index, ms) = sheet.position(elapsed);
        let center = index.unwrap_or(0);
        let size = if compact { 22. } else { 30. };
        let line = |i: usize| {
            let cue = &sheet.lines[i];
            let current = Some(i) == index;
            let mut text = StyledText::new(cue.text.clone());
            if current && let Some(range) = cue.word(ms) {
                text = text.with_highlights([(
                    range,
                    HighlightStyle {
                        color: Some(cx.theme().primary),
                        ..Default::default()
                    },
                )]);
            }
            div()
                .w_full()
                .flex_shrink_0()
                .min_h(px(size))
                .font_weight(FontWeight::BOLD)
                .line_height(relative(1.22))
                .text_size(px(if current { size + 2. } else { size }))
                .text_color(white().opacity(if current {
                    1.
                } else if i.abs_diff(center) <= 1 {
                    0.55
                } else {
                    0.28
                }))
                .child(text)
        };
        let gap = px(size * 0.65);
        let wing = || v_flex().flex_1().min_h_0().overflow_hidden().gap(gap);
        panel = panel
            .gap(gap)
            .child(
                wing()
                    .justify_end()
                    .children((center.saturating_sub(6)..center).map(line)),
            )
            .child(line(center))
            .child(wing().children((center + 1..(center + 7).min(sheet.lines.len())).map(line)));
        panel
    }

    fn sidebar(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let tx = self.tx.clone();
        let mut rows = v_flex()
            .id("playlists")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_1();
        for (i, list) in self.library.lists.iter().enumerate() {
            let id = list.id.clone();
            let (name, tx, only) = (
                list.name.clone(),
                self.tx.clone(),
                self.library.lists.len() == 1,
            );
            let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                playlist_menu(menu, &tx, &id, &name, only)
            };
            let id = list.id.clone();
            let selected = id == self.list;
            let row = h_flex()
                .id(("playlist", i))
                .gap_2()
                .h(px(54.))
                .flex_shrink_0()
                .pl_2()
                .pr_1()
                .rounded(px(10.))
                .cursor_pointer()
                .when(selected, |r| r.bg(cx.theme().primary.opacity(0.15)))
                .hover(|r| r.bg(rgba(0x50505055)))
                .child(
                    h_flex()
                        .id("open-list")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .gap_2()
                        .children(media::cover(
                            list.sets.first().and_then(|t| self.image(t)),
                            36.,
                        ))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(list.name.clone()))
                                .child(caption(count_label(list.sets.len()))),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.list = id.clone();
                            this.lyrics_open = false;
                            this.search.update(cx, |s, cx| s.set_value("", w, cx));
                            cx.notify();
                        })),
                )
                .child(more().dropdown_menu(menu.clone()));
            rows = rows.child(div().id(("playlist-menu", i)).child(row.context_menu(menu)));
        }
        let devices = self
            .library
            .devices
            .iter()
            .map(|d| (d.id.clone(), d.name.clone()))
            .collect::<Vec<_>>();
        let endpoint = self.library.endpoint.clone();
        let device = devices
            .iter()
            .find(|(id, _)| *id == endpoint)
            .map(|(_, n)| n.clone())
            .unwrap_or("Select Device".into());
        let output = self.tx.clone();
        let playing = self.state.playing;
        v_flex()
            .w(px(if compact { 185. } else { 210. }))
            .flex_shrink_0()
            .h_full()
            .px_2()
            .py_2()
            .gap_3()
            .child(
                h_flex()
                    .pl_2()
                    .justify_between()
                    .child(caption("Playlists").font_weight(FontWeight::SEMIBOLD))
                    .child(
                        Button::new("create")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .tooltip("New Playlist")
                            .on_click(move |_, w, cx| {
                                editor::edit(tx.clone(), String::new(), String::new(), None, w, cx)
                            }),
                    ),
            )
            .child(rows)
            .child(
                v_flex()
                    .pt_3()
                    .gap_2()
                    .border_t_1()
                    .border_color(rgb(0x333333))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(glyph("\u{E7F6}"))
                            .child(caption("Headphones")),
                    )
                    .child(
                        Button::new("output")
                            .w_full()
                            .child(
                                div()
                                    .w(px(if compact { 112. } else { 136. }))
                                    .truncate()
                                    .text_size(px(12.))
                                    .child(
                                        device
                                            .strip_prefix("Headphones (")
                                            .and_then(|name| name.strip_suffix(')'))
                                            .unwrap_or(&device)
                                            .to_owned(),
                                    ),
                            )
                            .child(Icon::new(IconName::ChevronDown).small())
                            .tooltip(if playing {
                                format!("{device} — Pause to change output")
                            } else {
                                device
                            })
                            .dropdown_menu_with_anchor(
                                Corner::BottomLeft,
                                move |mut menu, _, _| {
                                    if playing {
                                        return menu.label("Pause to change output");
                                    }
                                    for (id, name) in &devices {
                                        let (tx, id) = (output.clone(), id.clone());
                                        menu = menu.item(
                                            Item::new(name.clone())
                                                .checked(id == endpoint)
                                                .on_click(move |_, _, _| {
                                                    let _ = tx.send(json!({"op":"device","id":id}));
                                                }),
                                        );
                                    }
                                    menu.separator()
                                        .item(action(
                                            "Refresh Devices",
                                            &output,
                                            json!({"op":"refresh"}),
                                        ))
                                        .scrollable(true)
                                        .max_h(px(320.))
                                },
                            ),
                    ),
            )
    }
    fn transport(&self, compact: bool, width: Pixels, cx: &mut Context<Self>) -> Div {
        let state = &self.state;
        let active = self.active();
        let idx = active.and_then(|l| l.sets.iter().position(|t| t.id == state.active_set));
        let track = active
            .zip(idx)
            .map(|(l, i)| &l.sets[i])
            .or_else(|| {
                self.library
                    .live
                    .as_ref()
                    .filter(|t| t.id == state.active_set)
            })
            .or_else(|| self.current().and_then(|l| l.sets.first()));
        let skip = |id: &'static str, icon, tip, disabled| {
            let tx = self.tx.clone();
            let active_id = state.active_set.clone();
            Button::new(id)
                .ghost()
                .small()
                .child(glyph(icon))
                .tooltip(tip)
                .disabled(disabled || state.playing || state.loading)
                .on_click(move |_, _, _| {
                    let _ = tx.send(json!({"op":id,"id":active_id}));
                })
        };
        let accent = cx.theme().primary;
        let mut meters = v_flex().gap_1();
        for (line, history) in self.levels.iter().enumerate() {
            let mut bars = h_flex().gap(px(2.)).h(px(18.));
            for &sample in &history[if compact { 12 } else { 0 }..] {
                bars = bars.child(div().w(px(2.)).h(px(2. + sample * 16.)).rounded_full().bg(
                    if sample == 0. {
                        rgb(0x555555).into()
                    } else {
                        accent
                    },
                ));
            }
            meters = meters.child(
                h_flex()
                    .gap_2()
                    .child(caption(format!("Line {}", line + 1)))
                    .child(bars),
            );
        }
        let row = width - px(72.);
        let keep = (row / 3.).max(px(300.)).min(px(560.));
        let mut details = h_flex().flex_1().min_w_0().gap_3();
        if let Some(t) = track {
            details = details.children(media::cover(self.image(t), 44.)).child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(t.name.clone()),
                    )
                    .child(caption(self.playback_label()).truncate()),
            );
        } else {
            details = details.child(caption("No set selected"))
        }
        h_flex()
            .bg(wash(rgb(0x101010).into(), accent, 0.20))
            .h(px(80.))
            .flex_shrink_0()
            .px_5()
            .gap_4()
            .border_t_1()
            .border_color(rgba(0x50505066))
            .child(details)
            .child(
                v_flex()
                    .w(keep)
                    .items_center()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(skip(
                                "previous",
                                "\u{E892}",
                                "Queue Previous Set",
                                idx.unwrap_or(0) == 0,
                            ))
                            .child(
                                Button::new("toggle")
                                    .ghost()
                                    .child(
                                        glyph(if state.playing { PAUSE } else { PLAY })
                                            .text_size(px(22.)),
                                    )
                                    .tooltip(if state.playing { "Pause" } else { "Play" })
                                    .disabled(track.is_none() || state.loading)
                                    .on_click(cx.listener(|this, _, _, _| this.toggle())),
                            )
                            .child(skip(
                                "next",
                                "\u{E893}",
                                "Queue Next Set",
                                !idx.is_some_and(|i| i + 1 < active.unwrap().sets.len()),
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(caption(clock(state.position)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Slider::new(&self.seek).disabled(state.duration == 0)),
                            )
                            .child(caption(clock(state.duration))),
                    ),
            )
            .child(h_flex().flex_1().min_w_0().justify_end().child(meters))
    }
    fn playlist(&self, list: &Playlist, compact: bool, w: &Window, cx: &mut Context<Self>) -> Div {
        let count = list.sets.len();
        let accent = cx.theme().primary;
        let side = if compact {
            106.
        } else {
            (f32::from(w.viewport_size().height) * 0.22).clamp(134., 154.)
        };
        let (tx, id) = (self.tx.clone(), list.id.clone());
        let total = list
            .sets
            .iter()
            .map(|t| self.length(t))
            .sum::<Option<Duration>>();
        let (menu_tx, menu_id, menu_name, only) = (
            tx.clone(),
            id.clone(),
            list.name.clone(),
            self.library.lists.len() == 1,
        );
        let first = list.sets.first().map(|t| Self::play_cmd(&list.id, &t.id));
        let playing = self.state.playing && self.state.active_list == list.id;
        let loaded_here = self.state.active_list == list.id && !self.state.active_set.is_empty();
        let header = h_flex()
            .gap(rems(1.25))
            .p(if compact { px(16.) } else { px(24.) })
            .items_end()
            .flex_shrink_0()
            .children(media::cover(
                list.sets.first().and_then(|t| self.image(t)),
                side,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .line_height(relative(1.25))
                    .gap(px(if compact { 5. } else { 8. }))
                    .child(
                        caption("Playlist")
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        div()
                            .text_size(px(if compact { 24. } else { 32. }))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(list.name.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .text_size(px(13.))
                            .text_color(rgb(MUTED))
                            .child(count_label(count))
                            .when_some(total.filter(|_| count > 0), |row, d| {
                                row.child(total_time(d))
                            }),
                    )
                    .child(
                        h_flex()
                            .mt(rems(0.25))
                            .gap(rems(0.5))
                            .child(
                                Button::new("play-list")
                                    .primary()
                                    .rounded(px(9.))
                                    .disabled(
                                        (count == 0 && !playing)
                                            || self.state.loading
                                            || (self.state.playing && !playing),
                                    )
                                    .child(
                                        glyph(if playing { PAUSE } else { PLAY })
                                            .text_size(px(13.)),
                                    )
                                    .child(if playing { "Pause" } else { "Play" })
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        if loaded_here {
                                            this.toggle()
                                        } else if let Some(cmd) = &first {
                                            this.send(cmd.clone())
                                        }
                                    })),
                            )
                            .child(
                                Button::new("add")
                                    .label("Add Set")
                                    .icon(IconName::Plus)
                                    .outline()
                                    .rounded(px(9.))
                                    .on_click(move |_, w, cx| {
                                        editor::edit(
                                            tx.clone(),
                                            id.clone(),
                                            String::new(),
                                            Some(Track::default()),
                                            w,
                                            cx,
                                        )
                                    }),
                            )
                            .child(more().tooltip("Playlist Actions").dropdown_menu(
                                move |menu, _, _| {
                                    playlist_menu(menu, &menu_tx, &menu_id, &menu_name, only)
                                },
                            )),
                    ),
            );
        let mut table = v_flex().gap_0().child(header);
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut visible = 0;
        if count > 0 {
            table = table.child(
                h_flex()
                    .px_2()
                    .h(px(36.))
                    .bg(wash(rgba(0x171717cc).into(), accent, 0.28))
                    .border_b_1()
                    .border_color(wash(rgba(0x262626b3).into(), accent, 0.28))
                    .gap_3()
                    .text_color(rgb(MUTED))
                    .text_size(px(14.))
                    .child(div().w(px(28.)).text_center().child("#"))
                    .child(cell("Title"))
                    .child(cell(if compact { "Line 1" } else { "Line 1 (OBS)" }))
                    .child(cell(if compact {
                        "Line 2"
                    } else {
                        "Line 2 (Headphones)"
                    }))
                    .child(length_cell("Length"))
                    .child(div().w(px(24.))),
            );
        }
        for (i, t) in list.sets.iter().enumerate() {
            let file = |path: &str| {
                path.rsplit(['\\', '/'])
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            };
            let (a, b) = (file(&t.line1), file(&t.line2));
            if !query.is_empty()
                && ![&t.name, &a, &b]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&query))
            {
                continue;
            }
            let (tx, id, track) = (self.tx.clone(), list.id.clone(), t.clone());
            let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                track_menu(menu, &tx, &id, &track, i, count)
            };
            let list_id = list.id.clone();
            let id = t.id.clone();
            let active = self.state.active_set == id;
            let row = h_flex()
                .id(("set", i))
                .h(px(52.))
                .px_2()
                .gap_3()
                .border_b_1()
                .border_color(wash(rgba(0x262626b3).into(), accent, 0.28))
                .when(active, |r| r.bg(accent.opacity(0.15)))
                .hover(|s| s.bg(rgba(0x50505044)))
                .text_color(rgb(MUTED))
                .child(
                    h_flex()
                        .id("cue")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .gap_3()
                        .child(
                            div()
                                .w(px(28.))
                                .text_center()
                                .text_size(px(14.))
                                .when(active, |el| {
                                    el.child(
                                        glyph("\u{E8D6}").text_color(accent).text_size(px(12.)),
                                    )
                                })
                                .when(!active, |el| el.child((i + 1).to_string())),
                        )
                        .child(cell(t.name.clone()).text_color(white()))
                        .child(file_cell("line1", a, t.line1.clone()))
                        .child(file_cell("line2", b, t.line2.clone()))
                        .child(length_cell(
                            self.length(t)
                                .map(|d| {
                                    let s = d.as_secs();
                                    format!("{}:{:02}", s / 60, s % 60)
                                })
                                .unwrap_or_else(|| "—".into()),
                        ))
                        .on_click(cx.listener(move |this, _, _, _| {
                            this.cue(&list_id, &id);
                        })),
                )
                .child(more().dropdown_menu_with_anchor(Corner::TopRight, menu.clone()));
            table = table.child(
                div()
                    .id(("row", i))
                    .flex_shrink_0()
                    .child(row.context_menu(menu)),
            );
            visible += 1;
        }
        if visible == 0 {
            table = table.child(
                v_flex()
                    .items_center()
                    .py_8()
                    .gap_2()
                    .border_1()
                    .border_color(rgb(0x353535))
                    .rounded_lg()
                    .child(if count == 0 {
                        "No audio sets yet"
                    } else {
                        "No matching sets"
                    })
                    .child(caption(if count == 0 {
                        "Add a set to pair two audio files."
                    } else {
                        "Try another name or filename."
                    })),
            );
        }
        table
    }

    fn queue(&self, cx: &mut Context<Self>) -> Div {
        let mut queue = v_flex()
            .w(px(236.))
            .flex_shrink_0()
            .h_full()
            .px_3()
            .py_2()
            .gap_3()
            .child(caption("Queue").font_weight(FontWeight::SEMIBOLD));
        let Some(list) = self.active().or(self.current()) else {
            return queue;
        };
        let active = list.sets.iter().position(|t| t.id == self.state.active_set);
        let mut rows = v_flex()
            .id("queue")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_1();
        for (i, t) in list.sets.iter().enumerate().skip(active.unwrap_or(0)) {
            let current = active == Some(i);
            if current || i == active.map_or(0, |n| n + 1) {
                rows = rows.child(
                    caption(if current {
                        self.playback_label()
                    } else {
                        "Up Next"
                    })
                    .mt_3()
                    .mb_2()
                    .font_weight(FontWeight::SEMIBOLD),
                );
            }
            let (list_id, id) = (list.id.clone(), t.id.clone());
            rows = rows.child(
                h_flex()
                    .id(("queue-track", i))
                    .h(px(48.))
                    .flex_shrink_0()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|r| r.bg(rgba(0x50505044)))
                    .children(media::cover(self.image(t), 36.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .when(current, |r| r.text_color(cx.theme().primary))
                                    .child(t.name.clone()),
                            )
                            .child(caption(list.name.clone()).truncate()),
                    )
                    .on_click(cx.listener(move |this, _, _, _| {
                        this.cue(&list_id, &id);
                    })),
            );
        }
        if list.sets.is_empty() {
            queue = queue.child(caption("No sets queued"))
        }
        queue.child(rows)
    }
}

fn file_cell(id: &'static str, name: String, path: String) -> impl IntoElement {
    cell(name)
        .id(id)
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(path.clone()).build(w, cx))
}

fn length_cell(text: impl Into<SharedString>) -> Div {
    div()
        .w(px(52.))
        .flex_shrink_0()
        .text_right()
        .child(text.into())
}

fn total_time(duration: Duration) -> String {
    let s = duration.as_secs();
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m {}s", s / 60, s % 60),
        _ => format!("{}h {}m {}s", s / 3600, s / 60 % 60, s % 60),
    }
}

impl Render for Player {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = w.viewport_size().width;
        let compact = width < px(960.);
        let queue = self.queue_open.unwrap_or(width >= px(1200.));
        let sidebar = self.sidebar_open && !(compact && queue);
        let narrow = compact || (queue && sidebar && width < px(1130.));
        let accent = cx.theme().primary;
        let toolbar = h_flex()
            .h(px(40.))
            .flex_shrink_0()
            .px_3()
            .gap_2()
            .child(
                Button::new("sidebar")
                    .ghost()
                    .small()
                    .icon(IconName::PanelLeft)
                    .tooltip("Playlists")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sidebar_open = !sidebar;
                        if compact && !sidebar {
                            this.queue_open = Some(false)
                        }
                        cx.notify()
                    })),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("StarSplitter"),
            )
            .child(div().flex_1())
            .when(!self.lyrics_open, |el| {
                el.child(
                    div().w(px(190.)).child(
                        Input::new(&self.search)
                            .small()
                            .prefix(Icon::new(IconName::Search).small())
                            .cleanable(true),
                    ),
                )
            })
            .child(
                Button::new("autoplay")
                    .small()
                    .when(self.state.autoplay, |button| button.primary())
                    .when(!self.state.autoplay, |button| button.outline())
                    .label(if self.state.autoplay {
                        "Autoplay On"
                    } else {
                        "Autoplay Off"
                    })
                    .tooltip("Automatically play the next set when the current one ends")
                    .on_click(cx.listener(|this, _, _, _| {
                        this.send(json!({"op":"autoplay","enabled":!this.state.autoplay}));
                    })),
            )
            .child(
                Button::new("lyrics")
                    .ghost()
                    .small()
                    .label(if self.lyrics_open {
                        "Back to Playlist"
                    } else {
                        "Lyrics"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lyrics_open = !this.lyrics_open;
                        cx.notify()
                    })),
            )
            .child(
                Button::new("right")
                    .ghost()
                    .small()
                    .icon(IconName::PanelRight)
                    .tooltip("Queue")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.queue_open = Some(!queue);
                        cx.notify()
                    })),
            );
        let mut body = div()
            .id(SharedString::from(if self.lyrics_open {
                "lyrics-body".into()
            } else {
                format!("sets-{}", self.list)
            }))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(!self.lyrics_open, |el| el.overflow_y_scroll())
            .h_full()
            .rounded_t(px(15.))
            .border_1()
            .border_color(rgba(0x50505044))
            .bg(wash(rgb(0x0b0b0b).into(), accent, 0.22));
        if self.lyrics_open {
            body = body.child(self.lyrics_panel(narrow, w, cx));
        } else if let Some(list) = self.current() {
            body = body.child(self.playlist(list, narrow, w, cx))
        }
        let panels = h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(sidebar, |p| p.child(self.sidebar(compact, cx)))
            .when(!sidebar, |p| p.pl_2())
            .child(body)
            .when(queue, |p| p.child(self.queue(cx)))
            .when(!queue, |p| p.pr_2());
        v_flex()
            .size_full()
            .relative()
            .bg(wash(rgb(0x070707).into(), accent, 0.15))
            .text_color(rgb(0xfafafa))
            .text_size(px(14.))
            .child(toolbar)
            .child(panels)
            .child(self.transport(compact, width, cx))
            .children(Root::render_dialog_layer(w, cx))
            .children(Root::render_notification_layer(w, cx))
    }
}
