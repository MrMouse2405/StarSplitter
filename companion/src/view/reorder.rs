use super::*;

struct SetDrag {
    playlist: String,
    id: String,
    name: String,
    index: usize,
}

struct Preview {
    name: String,
    offset: Point<Pixels>,
    scroll: ScrollHandle,
}

impl Render for Preview {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.scroll.bounds();
        let mouse = w.mouse_position();
        if bounds.contains(&mouse) {
            let top = mouse.y - bounds.top();
            let bottom = bounds.bottom() - mouse.y;
            let step = (px(36.) - top).max(px(0.)) - (px(36.) - bottom).max(px(0.));
            let mut offset = self.scroll.offset();
            let next = (offset.y + step * 0.2).clamp(-self.scroll.max_offset().height, px(0.));
            if next != offset.y {
                offset.y = next;
                self.scroll.set_offset(offset);
                w.on_next_frame(|w, _| w.refresh());
            }
        }
        h_flex()
            .relative()
            .left(self.offset.x + px(12.))
            .top(self.offset.y + px(12.))
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(cx.theme().primary)
            .bg(cx.theme().secondary)
            .text_color(cx.theme().secondary_foreground)
            .max_w(px(245.))
            .shadow_md()
            .child(div().truncate().child(self.name.clone()))
    }
}

impl Player {
    pub(super) fn drag_source(
        &self,
        row: Stateful<Div>,
        list: &Playlist,
        t: &Track,
        i: usize,
        rail: bool,
    ) -> Stateful<Div> {
        if list.sets.len() < 2 || !self.state.balance.is_empty() {
            return row;
        }
        let scroll = if rail {
            &self.master_scroll
        } else {
            &self.table_scroll
        }
        .clone();
        let drag = SetDrag {
            playlist: list.id.clone(),
            id: t.id.clone(),
            name: t.name.clone(),
            index: i,
        };
        row.on_drag(drag, move |drag, offset, _, cx| {
            cx.new(|_| Preview {
                name: drag.name.clone(),
                offset,
                scroll: scroll.clone(),
            })
        })
    }

    pub(super) fn grip(&self, list: &Playlist, t: &Track, i: usize, rail: bool) -> Stateful<Div> {
        let enabled = list.sets.len() > 1 && self.state.balance.is_empty();
        let handle = h_flex()
            .id("reorder")
            .w(px(16.))
            .h(px(24.))
            .flex_shrink_0()
            .justify_center()
            .when(enabled, |r| {
                r.cursor(CursorStyle::OpenHand)
                    .hover(|r| r.bg(rgb(HIGHEST)))
                    .rounded_sm()
                    .tooltip(move |w, cx| {
                        Tooltip::new(if rail {
                            "Drag to reorder the Masterlist"
                        } else {
                            "Drag to reorder sets"
                        })
                        .build(w, cx)
                    })
            })
            .when(!enabled, |r| r.opacity(0.3))
            .child(v_flex().gap(px(2.)).children((0..3).map(|_| {
                h_flex()
                    .gap(px(2.))
                    .children((0..2).map(|_| div().size(px(2.)).rounded_full().bg(rgb(MUTED))))
            })));
        self.drag_source(handle, list, t, i, rail)
    }

    pub(super) fn drop_target(
        &self,
        row: Stateful<Div>,
        list: &Playlist,
        t: &Track,
        i: usize,
    ) -> Stateful<Div> {
        if !self.state.balance.is_empty() {
            return row;
        }
        let (playlist, target, tx) = (list.id.clone(), t.id.clone(), self.tx.clone());
        row.can_drop(move |value, _, _| {
            value
                .downcast_ref::<SetDrag>()
                .is_some_and(|d| d.playlist == playlist && d.index != i)
        })
        .drag_over::<SetDrag>(move |style, d, _, cx| {
            let style = style.border_color(cx.theme().primary);
            if d.index < i {
                style.border_b_2()
            } else {
                style.border_t_2()
            }
        })
        .on_drop(move |d: &SetDrag, _, _| {
            let _ = tx.send(json!({"op":"move","playlist":d.playlist,"id":d.id,"target":target}));
        })
    }
}
