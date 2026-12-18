use crate::pipe::{Commands, Track};
use gpui::*;
use gpui_component::{
    WindowExt,
    button::Button,
    dialog::DialogButtonProps,
    h_flex,
    input::{Input, InputState},
    notification::Notification,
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

fn file_input(idx: usize, field: &Entity<InputState>) -> Div {
    let label = [
        "Line 1 for OBS",
        "Line 2 for Headphones",
        "Lyrics (Optional)",
    ][idx];
    let input = Input::new(field);
    let field = field.clone();
    let browse = Button::new(("browse", idx))
        .label("Browse")
        .on_click(move |_, window, cx| {
            // A synchronous Windows picker pumps messages while GPUI is still
            // handling the click, re-entering its already borrowed app context.
            let picker = rfd::AsyncFileDialog::new()
                .set_parent(&PickerOwner(window))
                .set_title(label);
            let picker = if idx == 2 {
                picker.add_filter("LRC or Enhanced LRC", &["lrc", "elrc"])
            } else {
                picker.add_filter("Audio", &["wav", "mp3", "flac", "m4a", "aac", "wma"])
            };
            let field = field.downgrade();
            window
                .spawn(cx, async move |cx| {
                    if let Some(file) = picker.pick_file().await {
                        let path = file.path().to_string_lossy().into_owned();
                        let _ = field.update_in(cx, |input, window, cx| {
                            input.set_value(path, window, cx);
                        });
                    }
                })
                .detach();
        });
    v_flex().gap_1().child(label).child(
        h_flex()
            .gap_2()
            .child(div().flex_1().min_w_0().child(input))
            .child(browse),
    )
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
        Some(t) if t.id.is_empty() => "Add Set",
        Some(_) => "Edit Set",
        None if list.is_empty() => "New Playlist",
        None => "Rename Playlist",
    };
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder("Name")
            .default_value(name)
    });
    let files = track.map(|t| {
        (
            t.id,
            [t.line1, t.line2, t.lyrics]
                .into_iter()
                .enumerate()
                .map(|(i, path)| {
                    cx.new(|cx| {
                        InputState::new(window, cx)
                            .default_value(path)
                            .placeholder(if i == 2 {
                                "Choose an LRC file"
                            } else {
                                "Choose an audio file"
                            })
                    })
                })
                .collect::<Vec<_>>(),
        )
    });
    let focus = input.clone();
    window.open_dialog(cx,move |dialog,_,_|{
        let mut form=v_flex().gap_3().child(Input::new(&input));
        if let Some((_,paths))=&files{
            for (idx,path) in paths.iter().enumerate(){
                form=form.child(file_input(idx,path));
            }
        }
        let (tx,list,input,files)=(tx.clone(),list.clone(),input.clone(),files.clone());
        dialog.title(title).confirm().button_props(DialogButtonProps::default().ok_text("Save")).child(form)
            .on_ok(move|_,window,cx|{
                let name=input.read(cx).value().trim().to_string();
                if name.is_empty() || name.chars().count()>128 {
                    window.push_notification(Notification::warning("Enter a name of 1 to 128 characters."),cx);
                    return false
                }
                let cmd=if let Some((id,paths))=&files{
                    let [a,b,lyrics]=[0,1,2].map(|i|paths[i].read(cx).value().trim().to_string());
                    if a.eq_ignore_ascii_case(&b)|| ![&a,&b].iter().all(|p|std::path::Path::new(p).is_file()){
                        window.push_notification(Notification::warning("Choose two different, accessible audio files."),cx);
                        return false
                    }
                    if !lyrics.is_empty() && !std::path::Path::new(&lyrics).is_file(){
                        window.push_notification(Notification::warning("Choose an accessible lyrics file or clear the field."),cx);
                        return false
                    }
                    json!({"op":"saveSet","playlist":list,"id":id,"name":name,"line1":a,"line2":b,"lyrics":lyrics})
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
    let (title, op) = if id.is_some() {
        ("Remove Set?", "deleteSet")
    } else {
        ("Delete Playlist?", "deleteList")
    };
    window.open_dialog(cx, move |dialog, _, _| {
        let cmd = json!({"op":op,"playlist":list,"id":id});
        let tx = tx.clone();
        dialog
            .title(title)
            .confirm()
            .button_props(DialogButtonProps::default().ok_text(if id.is_some() {
                "Remove"
            } else {
                "Delete"
            }))
            .child(format!(
                "Remove “{name}”? Your audio files will stay on disk."
            ))
            .on_ok(move |_, _, _| tx.send(cmd.clone()).is_ok())
    });
}
