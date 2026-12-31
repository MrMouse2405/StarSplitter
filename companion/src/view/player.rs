use super::*;

// Draw in a common 24-unit box, independent of font baselines and side bearings.
fn media_icon(
    size: f32,
    color: Hsla,
    shapes: &'static [&'static [(f32, f32)]],
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let p = |(x, y): (f32, f32)| {
                point(
                    bounds.left() + bounds.size.width * (x / 24.),
                    bounds.top() + bounds.size.height * (y / 24.),
                )
            };
            for shape in shapes {
                let mut path = PathBuilder::fill();
                path.move_to(p(shape[0]));
                for vertex in &shape[1..] {
                    path.line_to(p(*vertex))
                }
                path.close();
                if let Ok(path) = path.build() {
                    w.paint_path(path, color)
                }
            }
        },
    )
    .size(px(size))
    .flex_shrink_0()
}

pub(super) fn play_icon(paused_button: bool, size: f32, color: Hsla) -> impl IntoElement {
    media_icon(
        size,
        color,
        if paused_button {
            &[
                &[(5., 4.), (10., 4.), (10., 20.), (5., 20.)],
                &[(14., 4.), (19., 4.), (19., 20.), (14., 20.)],
            ]
        } else {
            &[&[(6.5, 3.), (20.5, 12.), (6.5, 21.)]]
        },
    )
}

fn skip_icon(previous: bool, color: Hsla) -> impl IntoElement {
    media_icon(
        22.,
        color,
        if previous {
            &[
                &[(5., 5.), (8., 5.), (8., 19.), (5., 19.)],
                &[(19., 5.), (19., 19.), (9., 12.)],
            ]
        } else {
            &[
                &[(16., 5.), (19., 5.), (19., 19.), (16., 19.)],
                &[(5., 5.), (15., 12.), (5., 19.)],
            ]
        },
    )
}

impl Player {
    fn playback_label(&self) -> &'static str {
        let s = &self.state;
        if s.playing {
            "Playing"
        } else if s.loading {
            "Loading…"
        } else if s.active_set.is_empty() {
            "Ready to play"
        } else if s.duration == 0 {
            "Unavailable"
        } else if s.position >= s.duration {
            "Finished"
        } else if s.position > 0 {
            "Paused"
        } else {
            "Queued"
        }
    }

    pub(super) fn lyrics_panel(&self, width: f32, w: &Window, cx: &App) -> Div {
        let mut panel = v_flex()
            .h_full()
            .w(px(width))
            .flex_shrink_0()
            .overflow_hidden()
            .bg(rgb(SURFACE))
            .px_5();
        let track = self
            .active()
            .and_then(|l| l.sets.iter().find(|t| t.id == self.state.active_set))
            .or_else(|| {
                self.library
                    .live
                    .as_ref()
                    .filter(|t| t.id == self.state.active_set)
            });
        panel = panel.child(
            h_flex()
                .h(px(46.))
                .flex_shrink_0()
                .gap_3()
                .child("Lyrics")
                .when_some(track, |r, t| {
                    r.child(cell(t.name.clone()).text_right().text_color(rgb(MUTED)))
                }),
        );
        let sheet = match &self.sheet {
            Ok(sheet) => sheet,
            Err(message) => {
                return panel.child(
                    v_flex()
                        .flex_1()
                        .justify_center()
                        .child(caption(*message).text_center()),
                );
            }
        };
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
        let size = (width / 16.).clamp(17., 26.);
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
                .line_height(relative(1.25))
                .text_size(px(size))
                .text_color(white().opacity(if current {
                    1.
                } else if i.abs_diff(center) <= 1 {
                    0.55
                } else {
                    0.28
                }))
                .child(text)
        };
        let gap = px(size * 0.7);
        let wing = || v_flex().flex_1().min_h_0().overflow_hidden().gap(gap);
        let progress = ((ms - sheet.lines[center].start) as f32 / 350.).clamp(0., 1.);
        let offset = if center > 0 && self.state.playing {
            size * 1.95 * (1. - progress).powi(3)
        } else {
            0.
        };
        panel.child(
            v_flex()
                .relative()
                .top(px(offset))
                .flex_1()
                .min_h_0()
                .gap(gap)
                .child(
                    wing()
                        .justify_end()
                        .children((center.saturating_sub(10)..center).map(line)),
                )
                .child(line(center))
                .child(
                    wing().children((center + 1..(center + 11).min(sheet.lines.len())).map(line)),
                ),
        )
    }

    pub(super) fn transport(&self, width: f32, cx: &mut Context<Self>) -> Div {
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
        let busy = !state.balance.is_empty();
        let job = &state.balance_job;
        let preview = job.preview();
        let running = if preview { !job.paused } else { state.playing };
        let controls = if preview {
            job.duration > 0
        } else {
            !busy && track.is_some() && !state.loading
        };
        let skip = |id: &'static str, tip: &'static str, disabled| {
            if preview {
                let back = id == "previous";
                let frame = if back {
                    job.position.saturating_sub(480000)
                } else {
                    (job.position + 480000).min(job.duration)
                };
                let command = job.control("previewSeek", frame);
                return Button::new(id)
                    .ghost()
                    .rounded(px(20.))
                    .w(px(56.))
                    .px_0()
                    .label(if back { "−10 s" } else { "+10 s" })
                    .disabled(!controls || frame == job.position)
                    .on_click(cx.listener(move |this, _, _, _| this.send(command.clone())));
            }
            let disabled = disabled || state.loading || busy;
            let tx = self.tx.clone();
            let active_id = state.active_set.clone();
            Button::new(id)
                .ghost()
                .rounded(px(21.))
                .w(px(42.))
                .h(px(42.))
                .px_0()
                .child(skip_icon(
                    id == "previous",
                    if disabled {
                        rgb(0x938f99).into()
                    } else {
                        rgb(ON_SURFACE).into()
                    },
                ))
                .tooltip(tip)
                .disabled(disabled)
                .on_click(move |_, _, _| {
                    let _ = tx.send(json!({"op":id,"id":active_id}));
                })
        };
        let accent = cx.theme().primary;
        let dense = state.extra_frames.iter().filter(|&&n| n > 0).count() > 1;
        let mut meters = h_flex().gap_2();
        let mut column = v_flex().gap_1();
        let mut shown = 0;
        for (line, history) in self.levels.iter().enumerate() {
            if preview && line != job.output {
                continue;
            }
            if !preview && line >= 2 && state.extra_frames.get(line - 2).copied().unwrap_or(0) == 0
            {
                continue;
            }
            if shown == 3 {
                meters = meters.child(column);
                column = v_flex().gap_1();
                shown = 0;
            }
            shown += 1;
            let mut bars = h_flex().gap(px(2.)).h(px(18.));
            for &sample in &history[if dense {
                if width < 790. {
                    19
                } else if width < 960. {
                    15
                } else {
                    9
                }
            } else if width < 960. {
                12
            } else {
                0
            }..]
            {
                bars = bars.child(div().w(px(2.)).h(px(2. + sample * 16.)).rounded_full().bg(
                    if sample == 0. {
                        rgb(RULE).into()
                    } else {
                        accent
                    },
                ));
            }
            column = column.child(
                h_flex()
                    .gap_2()
                    .child(caption(format!(
                        "{}{}",
                        if dense { "L" } else { "Line " },
                        line + 1
                    )))
                    .child(bars),
            );
        }
        meters = meters.child(column);
        let mut details = h_flex().flex_1().min_w_0().gap_3();
        if busy {
            let status = match job.mode.as_str() {
                "auto" => "Auto-balancing",
                "measure" => "Analyzing",
                _ if job.duration == 0 => "Preparing preview…",
                _ if job.paused => "Preview paused",
                "loud" => "Loudest passage",
                "quiet" => "Quietest passage",
                _ => "Testing audio",
            };
            details = details
                .child(
                    Button::new("stop-job")
                        .danger()
                        .label(if preview { "Stop" } else { "Cancel" })
                        .on_click(
                            cx.listener(|this, _, _, _| this.send(json!({"op":"stopBalance"}))),
                        ),
                )
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(caption(status).text_color(accent))
                        .child(div().truncate().child(state.balance.clone())),
                );
        } else if let Some(t) = track {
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
                    .child(caption(self.playback_label())),
            );
        } else {
            details = details.child(caption("No set selected"))
        }
        let bar = h_flex()
            .bg(rgb(LOW))
            .border_t_1()
            .border_color(rgb(RULE))
            .mt_2()
            .h(px(if width > 960. { 92. } else { 80. }))
            .flex_shrink_0()
            .px_5()
            .gap_4()
            .child(details);
        if busy && !preview {
            return bar;
        }
        bar.child(
            v_flex()
                .w(px(
                    ((width - 72.) / 3.).clamp(if width < 790. { 250. } else { 300. }, 560.)
                ))
                .items_center()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(skip(
                            "previous",
                            if state.playing {
                                "Play Previous Set"
                            } else {
                                "Queue Previous Set"
                            },
                            idx.unwrap_or(0) == 0,
                        ))
                        .child(
                            Button::new("toggle")
                                .primary()
                                .rounded(px(21.))
                                .w(px(42.))
                                .h(px(42.))
                                .px_0()
                                .child(play_icon(running, 24., cx.theme().primary_foreground))
                                .tooltip(if running { "Pause" } else { "Play" })
                                .disabled(!controls)
                                .on_click(cx.listener(|this, _, _, _| {
                                    let job = &this.state.balance_job;
                                    if job.preview() {
                                        this.send(job.control("previewPause", 0))
                                    } else {
                                        this.toggle()
                                    }
                                })),
                        )
                        .child(skip(
                            "next",
                            if state.playing {
                                "Play Next Set"
                            } else {
                                "Queue Next Set"
                            },
                            !active.zip(idx).is_some_and(|(l, i)| i + 1 < l.sets.len()),
                        )),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(caption(clock(if preview {
                            job.position
                        } else {
                            state.position
                        })))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Slider::new(&self.seek).disabled(if preview {
                                    job.duration == 0
                                } else {
                                    state.duration == 0
                                })),
                        )
                        .child(caption(if preview {
                            clock(job.duration)
                        } else if state.active_set.is_empty() {
                            track
                                .and_then(|t| self.length(t))
                                .map(duration)
                                .unwrap_or_else(|| "—".into())
                        } else {
                            clock(state.duration)
                        })),
                ),
        )
        .child(h_flex().flex_1().min_w_0().justify_end().child(meters))
    }
}
