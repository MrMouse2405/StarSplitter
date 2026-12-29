//! StarSplitter library, playlist workspace, and transport. See ../NOTICE.md.
use super::*;
use gpui::prelude::*;
use gpui_component::{
    ActiveTheme, Disableable, Icon, IconName, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem as Item},
    slider::Slider,
    switch::Switch,
    tooltip::Tooltip,
    v_flex,
};

mod balance;
pub(crate) mod material;
mod player;
mod reorder;

use material::*;
fn route(i: usize) -> String {
    if i == 0 {
        "OBS".into()
    } else {
        format!("Output {i}")
    }
}

fn glyph(text: &'static str) -> Div {
    div()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(16.))
        .child(text)
}
fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}
fn cell(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().child(text.into())
}
fn fixed(width: f32, text: impl Into<SharedString>) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .truncate()
        .child(text.into())
}
fn count(n: usize) -> String {
    format!("{n} {}", if n == 1 { "set" } else { "sets" })
}
fn duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
fn more() -> Button {
    Button::new("actions")
        .ghost()
        .small()
        .icon(IconName::EllipsisVertical)
        .tooltip("More Actions")
}
fn action(name: impl Into<SharedString>, tx: &Commands, cmd: Value) -> Item {
    let tx = tx.clone();
    Item::new(name.into()).on_click(move |_, _, _| {
        let _ = tx.send(cmd.clone());
    })
}
fn track_menu(
    mut menu: PopupMenu,
    tx: &Commands,
    list: &str,
    t: &Track,
    index: usize,
    len: usize,
    targets: &[(String, String)],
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
    let remove = Item::new(if list == "master" {
        "Delete Set Everywhere"
    } else {
        "Remove from Playlist"
    })
    .on_click({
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
    menu = menu
        .item(action("Play from Start", tx, Player::play_cmd(list, &t.id)))
        .item(edit)
        .separator()
        .item(action("Move Up", tx, shift(-1)).disabled(index == 0))
        .item(action("Move Down", tx, shift(1)).disabled(index + 1 == len));
    if !targets.is_empty() {
        menu = menu.separator();
        for (id, name) in targets {
            menu = menu.item(action(
                format!("Add to {name}"),
                tx,
                json!({"op":"include","id":t.id,"playlist":id}),
            ));
        }
    }
    menu.separator()
        .item(remove)
        .scrollable(true)
        .max_h(px(360.))
}

impl Player {
    fn toolbar(&self, compact: bool, cx: &mut Context<Self>) -> Div {
        let tx = self.tx.clone();
        let devices = self
            .library
            .devices
            .iter()
            .map(|d| (d.id.clone(), d.name.clone()))
            .collect::<Vec<_>>();
        let endpoints = std::iter::once(self.library.endpoint.clone())
            .chain(self.library.outputs.clone())
            .collect::<Vec<_>>();
        let locked = self.state.playing || self.state.loading || !self.state.balance.is_empty();
        let switch = self.tx.clone();
        h_flex()
            .h(px(if compact { 56. } else { 68. }))
            .flex_shrink_0()
            .px_4()
            .gap_3()
            .when(!compact, |r| r.child(brand(cx)))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(if compact { 16. } else { 20. }))
                    .child("StarSplitter"),
            )
            .child(div().flex_1())
            .child(
                h_flex()
                    .w(px(if compact { 154. } else { 340. }))
                    .h(px(if compact { 34. } else { 38. }))
                    .rounded_full()
                    .px_3()
                    .bg(rgb(HIGH))
                    .child(
                        Input::new(&self.search)
                            .appearance(false)
                            .prefix(Icon::new(IconName::Search).small())
                            .cleanable(true),
                    ),
            )
            .child(div().flex_1())
            .child(
                Button::new("settings")
                    .ghost()
                    .icon(IconName::Settings)
                    .tooltip("Settings · Output Devices")
                    .dropdown_menu(move |mut menu, _, _| {
                        if locked {
                            return menu.label("Pause playback and previews to change outputs.");
                        }
                        for (n, endpoint) in endpoints.iter().enumerate() {
                            menu = menu.label(if n == 0 {
                                "Output 1 · Headphones".to_owned()
                            } else {
                                format!("Output {} · Optional Line {}", n + 1, n + 2)
                            });
                            if n > 0 {
                                menu = menu.item(
                                    action(
                                        "None",
                                        &tx,
                                        json!({"op":"device","output":n+1,"id":""}),
                                    )
                                    .checked(endpoint.is_empty()),
                                );
                            }
                            for (id, name) in &devices {
                                menu = menu.item(
                                    action(
                                        name.clone(),
                                        &tx,
                                        json!({"op":"device","output":n+1,"id":id}),
                                    )
                                    .checked(endpoint == id)
                                    .disabled(endpoint != id && endpoints.contains(id)),
                                );
                            }
                            menu = menu.separator();
                        }
                        menu.item(action("Refresh Devices", &tx, json!({"op":"refresh"})))
                            .scrollable(true)
                            .max_h(px(410.))
                    }),
            )
            .child(
                h_flex().gap_2().px_2().child("Autoplay").child(
                    Switch::new("autoplay")
                        .checked(self.state.autoplay)
                        .tooltip("Play the next set automatically")
                        .on_click(move |on, _, _| {
                            let _ = switch.send(json!({"op":"autoplay","enabled":on}));
                        }),
                ),
            )
            .child(
                Button::new("lyrics")
                    .when(!compact, |b| b.icon(IconName::PanelRight))
                    .label("Lyrics")
                    .when(self.lyrics_open, |b| b.custom(tonal(cx)))
                    .when(!self.lyrics_open, |b| b.outline())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lyrics_open = !this.lyrics_open;
                        cx.notify()
                    })),
            )
    }

    fn add(&self, id: &'static str, list: &str) -> Button {
        let (tx, list) = (self.tx.clone(), list.to_owned());
        let count = self.library.outputs.len();
        Button::new(id)
            .small()
            .ghost()
            .icon(IconName::Plus)
            .tooltip(if list == "master" {
                "Create a set in the Masterlist"
            } else {
                "Create a set in this playlist and the Masterlist"
            })
            .on_click(move |_, w, cx| {
                editor::edit(
                    tx.clone(),
                    list.clone(),
                    String::new(),
                    Some(Track {
                        extra: vec![String::new(); count],
                        ..Default::default()
                    }),
                    w,
                    cx,
                )
            })
    }
    fn targets(&self, t: &Track) -> Vec<(String, String)> {
        self.library
            .lists
            .iter()
            .filter(|l| l.id != "master" && !self.membership[&l.id].contains(&t.id))
            .map(|l| (l.id.clone(), l.name.clone()))
            .collect()
    }
    fn open_list(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        self.list = id;
        self.search.update(cx, |s, cx| s.set_value("", w, cx));
        cx.notify()
    }
    fn library_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let tx = self.tx.clone();
        let lists = self
            .library
            .lists
            .iter()
            .map(|l| (l.id.clone(), l.name.clone(), l.id == self.list))
            .collect::<Vec<_>>();
        Button::new("browse")
            .small()
            .outline()
            .icon(IconName::ChevronDown)
            .label("Playlists")
            .dropdown_menu(move |mut menu, _, _| {
                let tx = tx.clone();
                menu = menu
                    .item(Item::new("New Playlist…").on_click(move |_, w, cx| {
                        editor::edit(tx.clone(), String::new(), String::new(), None, w, cx)
                    }))
                    .separator();
                for (id, name, selected) in &lists {
                    let (id, view) = (id.clone(), view.clone());
                    menu = menu.item(Item::new(name.clone()).checked(*selected).on_click(
                        move |_, w, cx| {
                            let _ = view.update(cx, |this, cx| this.open_list(id.clone(), w, cx));
                        },
                    ));
                }
                menu.scrollable(true).max_h(px(295.))
            })
            .into_any_element()
    }
    fn rails(&self, width: f32, show_sets: bool, query: &str, cx: &mut Context<Self>) -> Div {
        let accent = cx.theme().primary;
        let rail = |title: &'static str, add: Button| {
            v_flex()
                .h_full()
                .w(px(width))
                .flex_shrink_0()
                .rounded(px(20.))
                .bg(rgb(LOW))
                .child(
                    h_flex()
                        .px_4()
                        .h(px(48.))
                        .flex_shrink_0()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(div().px_2().pb_3().child(add.w_full().outline().h(px(34.))))
        };
        let mut sets = v_flex()
            .id("master-sets")
            .track_scroll(&self.master_scroll)
            .flex_1()
            .min_h_0()
            .px_1()
            .overflow_y_scroll();
        if show_sets && let Some(master) = self.library.lists.first() {
            for (i, t) in master.sets.iter().enumerate() {
                if !matches_query(t, query) {
                    continue;
                }
                let (tx, track, targets, len, master_id) = (
                    self.tx.clone(),
                    t.clone(),
                    self.targets(t),
                    master.sets.len(),
                    master.id.clone(),
                );
                let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                    track_menu(menu, &tx, &master_id, &track, i, len, &targets)
                };
                let id = t.id.clone();
                let in_list = self
                    .membership
                    .get(&self.list)
                    .is_some_and(|ids| ids.contains(&id));
                let target = if in_list {
                    self.list.clone()
                } else {
                    master.id.clone()
                };
                let cmd = json!({"op":"include","playlist":self.list,"id":id});
                let (remove_tx, playlist, set, name) = (
                    self.tx.clone(),
                    self.list.clone(),
                    id.clone(),
                    t.name.clone(),
                );
                let tx = self.tx.clone();
                let row = h_flex()
                    .id(("master-item", i))
                    .h(px(44.))
                    .pl_2()
                    .rounded_full()
                    .hover(|r| r.bg(rgb(HIGHEST)))
                    .when(id == self.state.active_set, |r| r.text_color(accent))
                    .child(self.grip(master, t, i, true))
                    .child(
                        cell(t.name.clone())
                            .id("select")
                            .map(|r| self.drag_source(r, master, t, i, true))
                            .when(!self.state.playing, |r| r.cursor_pointer())
                            .tooltip({
                                let name = t.name.clone();
                                move |w, cx| Tooltip::new(name.clone()).build(w, cx)
                            })
                            .on_click(cx.listener(move |this, _, _, _| this.cue(&target, &id))),
                    )
                    .when(!in_list, |row| {
                        row.child(
                            Button::new("include")
                                .small()
                                .ghost()
                                .icon(IconName::Plus)
                                .tooltip("Add to Selected Playlist")
                                .on_click(move |_, _, _| {
                                    let _ = tx.send(cmd.clone());
                                }),
                        )
                    })
                    .when(in_list, |r| {
                        r.child(
                            Button::new("detach")
                                .small()
                                .ghost()
                                .child(Icon::new(IconName::Check).small().text_color(accent))
                                .tooltip("In this playlist · Click to remove")
                                .on_click(move |_, w, cx| {
                                    editor::remove(
                                        remove_tx.clone(),
                                        playlist.clone(),
                                        Some(set.clone()),
                                        name.clone(),
                                        w,
                                        cx,
                                    )
                                }),
                        )
                    })
                    .child(more().dropdown_menu(menu.clone()));
                sets = sets.child(
                    div()
                        .id(("all", i))
                        .map(|r| self.drop_target(r, master, t, i))
                        .flex_shrink_0()
                        .child(row.context_menu(menu)),
                );
            }
        }
        let mut playlists = v_flex()
            .id("playlists")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_1()
            .gap_1();
        for (i, list) in self.library.lists.iter().enumerate() {
            let (id, tx, name) = (list.id.clone(), self.tx.clone(), list.name.clone());
            let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                let (a, b, c) = (tx.clone(), id.clone(), name.clone());
                let (d, e, f) = (tx.clone(), id.clone(), name.clone());
                menu.item(Item::new("Rename Playlist").on_click(move |_, w, cx| {
                    editor::edit(a.clone(), b.clone(), c.clone(), None, w, cx)
                }))
                .separator()
                .item(Item::new("Delete Playlist").on_click(move |_, w, cx| {
                    editor::remove(d.clone(), e.clone(), None, f.clone(), w, cx)
                }))
            };
            let id = list.id.clone();
            let row = h_flex()
                .id(("playlist", i))
                .h(px(46.))
                .px_3()
                .rounded(px(12.))
                .when(id == self.list, |r| {
                    r.bg(cx.theme().secondary)
                        .text_color(cx.theme().secondary_foreground)
                })
                .when(id != self.list, |r| r.hover(|r| r.bg(rgb(HIGHEST))))
                .child(
                    h_flex()
                        .id("open")
                        .cursor_pointer()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .h_full()
                        .child(
                            glyph(if list.id == "master" {
                                "\u{E8F1}"
                            } else {
                                "\u{E90B}"
                            })
                            .text_color(if list.id == self.list {
                                accent
                            } else {
                                rgb(MUTED).into()
                            }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(list.name.clone()),
                        )
                        .child(caption(list.sets.len().to_string()).mr_1())
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.open_list(id.clone(), w, cx)),
                        ),
                );
            let wrapper = div().id(("playlist-menu", i)).flex_shrink_0();
            playlists = playlists.child(if list.id == "master" {
                wrapper.child(row)
            } else {
                wrapper.child(
                    row.child(more().dropdown_menu(menu.clone()))
                        .context_menu(menu),
                )
            });
        }
        let tx = self.tx.clone();
        let create = Button::new("new-playlist")
            .small()
            .icon(IconName::Plus)
            .tooltip("New Playlist")
            .label("New Playlist")
            .on_click(move |_, w, cx| {
                editor::edit(tx.clone(), String::new(), String::new(), None, w, cx)
            });
        h_flex()
            .h_full()
            .flex_shrink_0()
            .text_size(px(14.))
            .child(rail("Playlists", create).bg(rgb(SURFACE)).child(playlists))
            .when(show_sets, |r| {
                r.child(
                    rail(
                        "Sets Masterlist",
                        self.add("add-master", "master").label("New Set"),
                    )
                    .child(sets),
                )
            })
    }

    fn set_actions(&self, list: &Playlist, width: f32, cx: &App) -> Div {
        let mut tools = h_flex().gap_2().child(
            self.add("new-set", &list.id)
                .label("New Set")
                .custom(tonal(cx))
                .h(px(36.))
                .rounded(px(20.)),
        );
        if list.id != "master" {
            let available = self
                .library
                .lists
                .first()
                .into_iter()
                .flat_map(|l| &l.sets)
                .filter(|t| !self.membership[&list.id].contains(&t.id))
                .map(|t| (t.id.clone(), t.name.clone()))
                .collect::<Vec<_>>();
            let tx = self.tx.clone();
            let target = list.id.clone();
            tools = tools.child(
                Button::new("existing")
                    .small()
                    .h(px(36.))
                    .rounded(px(20.))
                    .outline()
                    .label(if width < 490. {
                        "Add Existing"
                    } else {
                        "Add from Masterlist"
                    })
                    .icon(IconName::ChevronDown)
                    .dropdown_menu(move |mut menu, _, _| {
                        if available.is_empty() {
                            return menu.label("No more sets to add. Use New Set.");
                        }
                        for (id, name) in &available {
                            menu = menu.item(action(
                                name.clone(),
                                &tx,
                                json!({"op":"include","playlist":target,"id":id}),
                            ));
                        }
                        menu.scrollable(true).max_h(px(265.))
                    }),
            );
        }
        tools
    }
    fn line_actions(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let count = self.library.outputs.len() + 2;
        let locked = self.state.playing || self.state.loading || !self.state.balance.is_empty();
        let mut tools = h_flex().gap_1().child(
            Button::new("add-column")
                .small()
                .custom(tab(cx, true))
                .h(px(32.))
                .icon(IconName::Plus)
                .when(width > 480., |b| b.label("Add Line"))
                .tooltip(if locked {
                    "Pause playback or stop the balancer first".into()
                } else if count >= self.library.max_lines {
                    format!("Maximum of {count} lines")
                } else {
                    format!("Add Line {} to all sets", count + 1)
                })
                .disabled(locked || count >= self.library.max_lines)
                .on_click(cx.listener(|this, _, _, _| this.send(json!({"op":"addLine"})))),
        );
        if count > 2 {
            let tx = self.tx.clone();
            tools=tools.child(Button::new("remove-line").small().ghost().icon(IconName::Minus)
                .when(width>680.,|b|b.label(format!("Remove Line {count}"))).disabled(locked)
                .tooltip(format!("Remove Line {count} across the library"))
                .on_click(move|_,w,cx|{
                    let tx=tx.clone();
                    w.open_dialog(cx,move|d,_,_|{
                        let tx=tx.clone();
                        d.title(format!("Remove Line {count}?")).confirm()
                            .button_props(gpui_component::dialog::DialogButtonProps::default().ok_text("Remove Line").ok_variant(gpui_component::button::ButtonVariant::Danger))
                            .child(format!("This removes Line {count} and its output assignment across the library. Clear any files on this line first."))
                            .on_ok(move|_,_,_|tx.send(json!({"op":"removeLine"})).is_ok())
                    });
                }));
        }
        tools
    }
    fn info(&self, list: &Playlist, query: &str, width: f32, cx: &mut Context<Self>) -> Div {
        let accent = cx.theme().primary;
        let count = self.library.outputs.len() + 2;
        let compact = width < 435. + 91. * count as f32;
        let master = list.id == "master";
        let actions = 100.;
        let empty: Vec<_> = (0..count)
            .map(|n| n >= 2 && list.sets.iter().all(|t| t.extra[n - 2].is_empty()))
            .collect();
        let title_width = if compact {
            width - 328.
        } else {
            ((width - 300. - 91. * count as f32).max(0.) * 0.45 + 135.).min(320.)
        };
        let top = v_flex().w_full();
        if !list.sets.iter().any(|t| matches_query(t, query)) {
            let (title, hint) = if !query.is_empty() {
                ("No matching sets", "Try another title or filename.")
            } else if master {
                (
                    "Your Masterlist is empty",
                    "Choose New Set to pair your OBS and headphone files.",
                )
            } else {
                (
                    "This playlist is empty",
                    "Add a set from the Masterlist or create a new one.",
                )
            };
            return top.child(
                v_flex()
                    .p_5()
                    .items_center()
                    .gap_2()
                    .child(title)
                    .child(caption(hint).text_center())
                    .when(!query.is_empty(), |s| {
                        s.child(
                            Button::new("clear-search")
                                .small()
                                .outline()
                                .label("Clear Search")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.search.update(cx, |s, cx| s.set_value("", w, cx))
                                })),
                        )
                    }),
            );
        }
        let mut header = table_row()
            .h(px(if compact { 36. } else { 56. }))
            .bg(rgb(LOW))
            .text_color(rgb(MUTED))
            .child(fixed(44., "#").pl_5())
            .child(fixed(title_width, "Title"))
            .child(fixed(52., "Length"));
        for (i, &unused) in empty.iter().enumerate() {
            if compact {
                break;
            }
            header = header.child(
                v_flex()
                    .when(!unused, |r| r.flex_1())
                    .when(unused, |r| r.w(px(80.)).flex_shrink_0())
                    .min_w_0()
                    .child(
                        div()
                            .text_color(rgb(ON_SURFACE))
                            .child(format!("Line {}", i + 1)),
                    )
                    .child(caption(route(i)).truncate()),
            );
        }
        header = header
            .when(compact, |r| r.child(div().flex_1()))
            .child(fixed(52., "Lyrics").text_center())
            .child(fixed(actions, "Actions").text_center());
        let mut table = top.child(header);
        for (i, t) in list.sets.iter().enumerate() {
            if !matches_query(t, query) {
                continue;
            }
            let (tx, track, targets, len, list_id) = (
                self.tx.clone(),
                t.clone(),
                self.targets(t),
                list.sets.len(),
                list.id.clone(),
            );
            let menu = move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                track_menu(menu, &tx, &list_id, &track, i, len, &targets)
            };
            let (id, list_id) = (t.id.clone(), list.id.clone());
            let mut details = h_flex()
                .id("cue")
                .map(|r| self.drag_source(r, list, t, i, false))
                .flex_1()
                .min_w_0()
                .gap_2()
                .h_full()
                .when(!self.state.playing, |r| r.cursor_pointer())
                .child(fixed(20., (i + 1).to_string()).text_color(rgb(MUTED)))
                .child(
                    fixed(title_width, t.name.clone())
                        .font_weight(FontWeight::MEDIUM)
                        .id("name")
                        .tooltip({
                            let name = t.name.clone();
                            move |w, cx| Tooltip::new(name.clone()).build(w, cx)
                        }),
                )
                .child(
                    fixed(52., self.length(t).map(duration).unwrap_or("—".into()))
                        .text_color(rgb(MUTED)),
                )
                .on_click(cx.listener(move |this, _, _, _| this.cue(&list_id, &id)));
            for (n, path) in t.paths().enumerate() {
                if compact {
                    break;
                }
                let path = path.clone();
                let file = if path.is_empty() {
                    "—"
                } else {
                    path.rsplit(['\\', '/']).next().unwrap_or_default()
                };
                let file_cell = if empty[n] {
                    fixed(80., file.to_owned())
                } else {
                    cell(file.to_owned())
                };
                details = details.child(
                    file_cell
                        .id(("file", n))
                        .text_color(if path.is_empty() {
                            rgb(0x938f99)
                        } else {
                            rgb(MUTED)
                        })
                        .when(!path.is_empty(), |c| {
                            c.tooltip(move |w, cx| {
                                Tooltip::new(editor::filename(&path).to_owned()).build(w, cx)
                            })
                        }),
                );
            }
            let (tx, target, track) = (self.tx.clone(), list.id.clone(), t.clone());
            let edit = Button::new("edit-set")
                .small()
                .ghost()
                .child(glyph("\u{E70F}"))
                .tooltip("Edit Set")
                .on_click(move |_, w, cx| {
                    editor::edit(
                        tx.clone(),
                        target.clone(),
                        track.name.clone(),
                        Some(track.clone()),
                        w,
                        cx,
                    )
                });
            let (tx, target, id, name) = (
                self.tx.clone(),
                list.id.clone(),
                t.id.clone(),
                t.name.clone(),
            );
            let remove = Button::new("remove-set")
                .small()
                .ghost()
                .when(master, |b| b.child(glyph("\u{E74D}")))
                .when(!master, |b| b.icon(IconName::Minus))
                .tooltip(if master {
                    "Delete Set Everywhere"
                } else {
                    "Remove from This Playlist"
                })
                .on_click(move |_, w, cx| {
                    editor::remove(
                        tx.clone(),
                        target.clone(),
                        Some(id.clone()),
                        name.clone(),
                        w,
                        cx,
                    )
                });
            let row = table_row()
                .when(compact, |r| r.border_b_0())
                .id(("track", i))
                .hover(|r| r.bg(rgb(HIGHEST)))
                .when(self.state.active_set == t.id, |r| {
                    r.bg(accent.opacity(0.12)).text_color(accent)
                })
                .child(self.grip(list, t, i, false))
                .child(
                    details.when(compact, |r| r.child(div().flex_1())).child(
                        h_flex()
                            .w(px(52.))
                            .justify_center()
                            .flex_shrink_0()
                            .when(t.lyrics.is_empty(), |r| {
                                r.text_color(rgb(0x938f99)).child("—")
                            })
                            .when(!t.lyrics.is_empty(), |r| {
                                r.text_color(accent)
                                    .child(Icon::new(IconName::CircleCheck).small())
                            }),
                    ),
                )
                .child(
                    h_flex()
                        .w(px(actions))
                        .justify_center()
                        .child(edit)
                        .child(remove)
                        .child(more().dropdown_menu_with_anchor(Corner::TopRight, menu.clone())),
                );
            let mut group = v_flex().w_full().child(row);
            if compact {
                let mut files = h_flex()
                    .px_3()
                    .pb_2()
                    .gap_2()
                    .text_size(px(11.))
                    .text_color(rgb(MUTED));
                for (shown, (n, path)) in t
                    .paths()
                    .enumerate()
                    .filter(|(_, path)| !path.is_empty())
                    .enumerate()
                {
                    if shown > 0 && shown % 3 == 0 {
                        group = group.child(files);
                        files = h_flex()
                            .px_3()
                            .pb_2()
                            .gap_2()
                            .text_size(px(11.))
                            .text_color(rgb(MUTED));
                    }
                    let path = path.clone();
                    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
                    files = files.child(
                        cell(format!("Line {}: {name}", n + 1))
                            .id(("path", n))
                            .tooltip(move |w, cx| {
                                Tooltip::new(editor::filename(&path).to_owned()).build(w, cx)
                            }),
                    );
                }
                group = group.child(files).border_b_1().border_color(rgb(RULE));
            }
            table = table.child(
                div()
                    .id(("track-menu", i))
                    .map(|r| self.drop_target(r, list, t, i))
                    .flex_shrink_0()
                    .child(group.id("actions-group").context_menu(menu)),
            );
        }
        table
    }
    fn workspace(
        &self,
        list: &Playlist,
        query: &str,
        width: f32,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let narrow = width < 740.;
        let mut tabs = h_flex()
            .h(px(if narrow { 44. } else { 52. }))
            .px_3()
            .gap_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(RULE));
        if collapsed {
            tabs = tabs.child(self.library_menu(cx));
        }
        for (i, title) in (if narrow {
            ["Sets", "Balancer"]
        } else {
            ["Playlist Info", "Audio Balancer"]
        })
        .iter()
        .enumerate()
        {
            let balance = i == 1;
            let selected = self.balancing == balance;
            tabs = tabs.child(
                v_flex()
                    .h_full()
                    .justify_end()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new(("tab", i))
                            .when(narrow, |b| b.small())
                            .label(*title)
                            .custom(tab(cx, selected))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.balancing = balance;
                                cx.notify()
                            })),
                    )
                    .child(
                        div()
                            .h(px(3.))
                            .w(relative(0.74))
                            .rounded_t(px(3.))
                            .when(selected, |r| r.bg(cx.theme().primary)),
                    ),
            );
        }
        let total = list
            .sets
            .iter()
            .map(|t| self.length(t))
            .sum::<Option<Duration>>();
        let mut summary = h_flex()
            .flex_shrink_0()
            .gap_3()
            .children(media::cover(
                list.sets.first().and_then(|t| self.image(t)),
                if narrow { 40. } else { 64. },
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(if narrow { 23. } else { 34. }))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(list.name.clone()),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .text_size(px(13.))
                            .text_color(rgb(MUTED))
                            .child(count(list.sets.len()))
                            .when_some(total, |r, d| {
                                r.child("·").child(format!("{} total", duration(d)))
                            }),
                    ),
            );
        if list.id != "master" {
            let (tx, id, name) = (self.tx.clone(), list.id.clone(), list.name.clone());
            let rename = Button::new("rename-list")
                .small()
                .ghost()
                .child(glyph("\u{E70F}"))
                .when(width > 615., |b| b.label("Rename"))
                .tooltip("Rename Playlist")
                .on_click(move |_, w, cx| {
                    editor::edit(tx.clone(), id.clone(), name.clone(), None, w, cx)
                });
            let (tx, id, name) = (self.tx.clone(), list.id.clone(), list.name.clone());
            let delete = Button::new("delete-list")
                .small()
                .ghost()
                .child(glyph("\u{E74D}"))
                .when(width > 615., |b| b.label("Delete Playlist"))
                .tooltip("Delete Playlist")
                .on_click(move |_, w, cx| {
                    editor::remove(tx.clone(), id.clone(), None, name.clone(), w, cx)
                });
            summary = summary.child(rename).child(delete);
        }
        let mut heading = v_flex()
            .relative()
            .flex_shrink_0()
            .gap_3()
            .px(px(if narrow { 14. } else { 24. }))
            .py(px(if narrow { 12. } else { 20. }))
            .rounded_t(px(if narrow { 16. } else { 20. }))
            .bg(rgb(HIGH))
            .child(summary);
        if !self.balancing {
            let active = self.state.active_list == list.id;
            let pause = active && self.state.playing;
            let cmd = list.sets.first().map(|t| Self::play_cmd(&list.id, &t.id));
            let buttons = h_flex()
                .gap_2()
                .child(
                    Button::new("play-list")
                        .primary()
                        .rounded(px(24.))
                        .h(px(36.))
                        .disabled(
                            (!pause && cmd.is_none())
                                || self.state.loading
                                || (!active && self.state.playing)
                                || !self.state.balance.is_empty(),
                        )
                        .child(player::play_icon(pause, 18., cx.theme().primary_foreground))
                        .child(if pause {
                            "Pause"
                        } else if active
                            && self.state.position > 0
                            && self.state.position < self.state.duration
                        {
                            "Resume"
                        } else if narrow || list.id == "master" {
                            "Play"
                        } else {
                            "Play Playlist"
                        })
                        .on_click(cx.listener(move |this, _, _, _| {
                            if active && this.state.position < this.state.duration {
                                this.toggle()
                            } else if let Some(cmd) = &cmd {
                                this.send(cmd.clone())
                            }
                        })),
                )
                .child(self.set_actions(list, width, cx));
            heading = heading.child(buttons);
            tabs = tabs
                .child(div().flex_1())
                .child(self.line_actions(width, cx));
        }
        let body = v_flex()
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .rounded(px(if narrow { 16. } else { 20. }))
            .bg(rgb(CONTAINER));
        let table = if self.balancing {
            v_flex()
                .w_full()
                .child(heading)
                .child(tabs)
                .child(div().pt_3().child(self.balancer(list, query, width, cx)))
        } else {
            v_flex()
                .w_full()
                .child(heading)
                .child(tabs)
                .child(self.info(list, query, width, cx))
        };
        body.child(
            div()
                .id(SharedString::from(format!(
                    "table-{}-{}",
                    list.id, self.balancing
                )))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&self.table_scroll)
                .child(table),
        )
    }
}

fn table_row() -> Div {
    h_flex()
        .h(px(56.))
        .px_4()
        .gap_2()
        .w_full()
        .flex_shrink_0()
        .border_b_1()
        .border_color(rgb(RULE))
        .text_size(px(14.))
}
fn matches_query(t: &Track, query: &str) -> bool {
    query.is_empty()
        || std::iter::once(&t.name)
            .chain(t.paths())
            .any(|s| s.to_lowercase().contains(query))
}
impl Render for Player {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.scroll_context.0 != self.list || self.scroll_context.1 != self.balancing {
            self.table_scroll = ScrollHandle::new();
            self.scroll_context = (self.list.clone(), self.balancing);
        }
        self.sync_trims(w, cx);
        let width = f32::from(w.viewport_size().width);
        let lyrics = if self.lyrics_open {
            (width * 0.31).clamp(216., 480.).min(width - 410.)
        } else {
            0.
        };
        let inset = if width < 960. { 4. } else { 12. };
        let available = width - lyrics - 2. * inset;
        let rail = (available * 0.155).clamp(176., 250.);
        let collapsed = available < 790.;
        let show_sets = available >= 1160. && self.list != "master";
        let workspace = available
            - if collapsed {
                0.
            } else if show_sets {
                2. * rail + 8.
            } else {
                rail + 8.
            };
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut panels = h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(px(inset))
            .when(!collapsed, |r| {
                r.child(self.rails(rail, show_sets, &query, cx))
                    .child(div().w(px(8.)))
            });
        if let Some(list) = self.current() {
            panels = panels.child(self.workspace(list, &query, workspace, collapsed, cx));
        }
        if self.lyrics_open {
            panels = panels.child(self.lyrics_panel(lyrics, w, cx));
        }
        v_flex()
            .size_full()
            .relative()
            .bg(rgb(SURFACE))
            .text_color(rgb(ON_SURFACE))
            .text_size(px(14.))
            .child(self.toolbar(width < 960., cx))
            .child(panels)
            .child(self.transport(width, cx))
            .children(Root::render_dialog_layer(w, cx))
            .children(Root::render_notification_layer(w, cx))
    }
}
