use crate::pipe::{Commands, Track};
use gpui::prelude::*;
use gpui::*;
use gpui_component::{
    ActiveTheme, IconName, WindowExt,
    button::{Button, ButtonVariant, ButtonVariants},
    dialog::DialogButtonProps,
    h_flex,
    input::{Input, InputState},
    menu::{ContextMenuExt, PopupMenuItem},
    notification::Notification,
    tooltip::Tooltip,
    v_flex,
};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle};
use serde_json::json;

// GPUI 0.2.2 implements the HWND but panics when asked for the display.
// Windows has a single, handle-free display descriptor.
struct PickerOwner<'a>(&'a Window);
impl HasDisplayHandle for PickerOwner<'_> {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}
impl HasWindowHandle for PickerOwner<'_> {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError> {
        HasWindowHandle::window_handle(self.0)
    }
}

pub fn filename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or_default()
}

#[derive(Default)]
struct FileChoice {
    path: String,
    length: Option<String>,
}

fn measure_file(field: WeakEntity<FileChoice>, path: String, window: &mut Window, cx: &mut App) {
    if path.is_empty() {
        return;
    }
    window
        .spawn(cx, async move |cx| {
            let file = path.clone();
            let duration = cx
                .background_executor()
                .spawn(async move { crate::media::read(&file).duration })
                .await;
            let _ = field.update_in(cx, |choice, window, _| {
                if choice.path == path {
                    choice.length = Some(
                        duration
                            .map(|d| {
                                format!(
                                    "{}:{:02}.{:03}",
                                    d.as_secs() / 60,
                                    d.as_secs() % 60,
                                    d.subsec_millis()
                                )
                            })
                            .unwrap_or_else(|| "Unknown".into()),
                    );
                    window.refresh();
                }
            });
        })
        .detach();
}

fn file_input(idx: usize, lyrics: bool, field: &Entity<FileChoice>, cx: &App) -> Div {
    let label = if lyrics {
        "Lyrics".to_owned()
    } else {
        format!("Line {}", idx + 1)
    };
    let route = match idx {
        0 => "OBS".to_owned(),
        1 => "Output 1 · Headphones".to_owned(),
        _ if lyrics => "LRC or Enhanced LRC".to_owned(),
        _ => format!("Output {idx}"),
    };
    let title = format!("{label} · {route}");
    let name = filename(&field.read(cx).path).to_owned();
    let length = field.read(cx).length.clone();
    let selected = !name.is_empty();
    let clear = field.clone();
    let field = field.downgrade();
    let browse = Button::new(("browse", idx))
        .w(px(110.))
        .when(selected, |b| b.primary())
        .when(!selected, |b| b.icon(IconName::FolderOpen))
        .label(if selected { "Change" } else { "Browse" })
        .on_click(move |_, window, cx| {
            // A synchronous Windows picker pumps messages while GPUI is still
            // handling the click, re-entering its already borrowed app context.
            let picker = rfd::AsyncFileDialog::new()
                .set_parent(&PickerOwner(window))
                .set_title(&title);
            let picker = if lyrics {
                picker.add_filter("LRC or Enhanced LRC", &["lrc", "elrc"])
            } else {
                picker.add_filter("Audio", &["wav", "mp3", "flac", "m4a", "aac", "wma"])
            };
            let field = field.clone();
            window
                .spawn(cx, async move |cx| {
                    if let Some(file) = picker.pick_file().await {
                        let path = file.path().to_string_lossy().into_owned();
                        let _ = field.update_in(cx, |value, window, cx| {
                            *value = FileChoice { path, length: None };
                            window.refresh();
                            if !lyrics {
                                measure_file(cx.weak_entity(), value.path.clone(), window, cx);
                            }
                        });
                    }
                })
                .detach();
        });
    h_flex()
        .flex_shrink_0()
        .h(px(60.))
        .px_3()
        .gap_3()
        .bg(cx.theme().popover)
        .rounded(px(10.))
        .child(
            v_flex()
                .w(px(154.))
                .flex_shrink_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(cx.theme().muted_foreground)
                        .child(route),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(if selected {
                    cx.theme().foreground
                } else {
                    cx.theme().muted_foreground
                })
                .child(if selected {
                    name.clone()
                } else {
                    "No file selected".into()
                })
                .id(("filename", idx))
                .when(selected, |r| {
                    r.tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx))
                })
                .map(|r| {
                    if selected && idx >= 2 {
                        r.context_menu(move |menu, _, _| {
                            let clear = clear.clone();
                            menu.item(PopupMenuItem::new("Remove file").on_click(
                                move |_, w, cx| {
                                    clear.update(cx, |value, _| *value = FileChoice::default());
                                    w.refresh();
                                },
                            ))
                        })
                        .into_any_element()
                    } else {
                        r.into_any_element()
                    }
                }),
        )
        .when(selected && !lyrics, |r| {
            r.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(13.))
                    .text_color(cx.theme().primary)
                    .child(length.unwrap_or_else(|| "…".into())),
            )
        })
        .child(browse)
}

pub fn edit(
    tx: Commands,
    list: String,
    name: String,
    track: Option<Track>,
    window: &mut Window,
    cx: &mut App,
) {
    let title = match &track {
        Some(t) if t.id.is_empty() => "New Set",
        Some(_) => "Edit Set",
        None if list.is_empty() => "New Playlist",
        None => "Rename Playlist",
    };
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(if track.is_some() {
                "Enter a set name"
            } else {
                "Playlist name"
            })
            .default_value(name)
    });
    let files = track.map(|t| {
        let lines = t.extra.len() + 2;
        (
            t.id,
            [t.line1, t.line2]
                .into_iter()
                .chain(t.extra)
                .chain([t.lyrics])
                .enumerate()
                .map(|(i, path)| {
                    let field = cx.new(|_| FileChoice { path, length: None });
                    if i < lines {
                        measure_file(field.downgrade(), field.read(cx).path.clone(), window, cx);
                    }
                    field
                })
                .collect::<Vec<_>>(),
        )
    });
    let focus = input.clone();
    window.open_dialog(cx,move |dialog,w,cx|{
        let mut form=v_flex().id("set-fields").max_h(w.viewport_size().height*0.82-px(144.)).overflow_y_scroll().gap_2();
        if files.is_some(){
            form=form.child(div().font_weight(FontWeight::MEDIUM).child("Set name"));
        }
        form=form.child(div().flex_shrink_0().child(Input::new(&input)));
        if let Some((_,paths))=&files{
            for (idx,path) in paths.iter().enumerate(){
                if idx==0 || idx==2{
                    form=form.child(div().mt_2().flex_shrink_0().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().primary).child(if idx==0{"Required audio"}else{"Optional files"}));
                }
                form=form.child(file_input(idx,idx+1==paths.len(),path,cx));
            }
        }
        let (tx,list,input,files)=(tx.clone(),list.clone(),input.clone(),files.clone());
        let dialog=if files.is_some(){dialog.width(px(608.)).margin_top(w.viewport_size().height*0.08)}else{dialog};
        let save=if files.is_some(){"Save Set"}else{"Save"};
        dialog.title(div().text_size(px(22.)).font_weight(FontWeight::MEDIUM).child(title)).confirm()
            .button_props(DialogButtonProps::default().ok_text(save)).child(form)
            .on_ok(move|_,window,cx|{
                let name=input.read(cx).value().trim().to_string();
                if name.is_empty() || name.chars().count()>128 {
                    window.push_notification(Notification::warning("Enter a name of 1 to 128 characters."),cx);
                    return false
                }
                let cmd=if let Some((id,paths))=&files{
                    let values=paths.iter().map(|p|p.read(cx).path.clone()).collect::<Vec<_>>();
                    let [a,b,extra @ ..,lyrics]=values.as_slice() else{return false};
                    if a.eq_ignore_ascii_case(&b)|| ![&a,&b].iter().all(|p|std::path::Path::new(p).is_file()){
                        window.push_notification(Notification::warning("Choose two different, accessible audio files."),cx);
                        return false
                    }
                    if !lyrics.is_empty() && !std::path::Path::new(&lyrics).is_file(){
                        window.push_notification(Notification::warning("Choose an accessible lyrics file or clear the field."),cx);
                        return false
                    }
                    if let Some(i)=extra.iter().position(|c|!c.is_empty() && !std::path::Path::new(c).is_file()){
                        window.push_notification(Notification::warning(format!("Choose an accessible Line {} file or clear the field.",i+3)),cx);
                        return false
                    }
                    json!({"op":"saveSet","playlist":list,"id":id,"name":name,"line1":a,"line2":b,"extra":extra,"lyrics":lyrics})
                }else{
                    json!({"op":if list.is_empty(){"addList"}else{"renameList"},"playlist":list,"name":name})
                };
                tx.send(cmd).is_ok()
            })
    });
    focus.update(cx, |input, cx| input.focus(window, cx));
}

pub fn remove(
    tx: Commands,
    list: String,
    id: Option<String>,
    name: String,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, op, confirm, message) = match (id.is_some(), list.as_str()) {
        (false, _) => (
            "Delete playlist?",
            "deleteList",
            "Delete Playlist",
            format!(
                "“{name}” and its custom order and gain settings will be deleted. All sets stay in the Masterlist."
            ),
        ),
        (true, "master") => (
            "Delete set everywhere?",
            "deleteSet",
            "Delete Everywhere",
            format!(
                "“{name}” will be removed from the Masterlist and every playlist. Audio and lyrics files stay on disk."
            ),
        ),
        _ => (
            "Remove set from this playlist?",
            "deleteSet",
            "Remove from Playlist",
            format!(
                "“{name}” will lose its position and gain settings in this playlist only. The Masterlist and other playlists keep the set."
            ),
        ),
    };
    window.open_dialog(cx, move |dialog, _, _| {
        let cmd = json!({"op":op,"playlist":list,"id":id});
        let tx = tx.clone();
        dialog
            .title(title)
            .confirm()
            .button_props(
                DialogButtonProps::default()
                    .ok_text(confirm)
                    .ok_variant(ButtonVariant::Danger),
            )
            .child(message.clone())
            .on_ok(move |_, _, _| tx.send(cmd.clone()).is_ok())
    });
}
