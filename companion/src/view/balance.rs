use super::*;

// Equal time intervals, left to right. Values are measured before the output limiter.
fn graph(peaks: &[f32], db: f32, playhead: Option<f32>) -> Div {
    let mut bars = h_flex()
        .flex_1()
        .min_w_0()
        .items_end()
        .gap(px(1.))
        .h(px(30.));
    let mut peak = f32::NEG_INFINITY;
    for &v in peaks {
        let level = 20. * v.log10() + db;
        peak = peak.max(level);
        let color = if level > 0. {
            0xff686e
        } else if level >= -3. {
            0xffab59
        } else if level >= -9. {
            0xffdc76
        } else if level >= -18. {
            0x88e69e
        } else {
            0x50cfc5
        };
        bars = bars.child(
            div()
                .flex_1()
                .h(px(1. + 29. * ((level + 42.) / 42.).clamp(0., 1.)))
                .bg(linear_gradient(
                    0.,
                    linear_color_stop(rgb(0x35afad), 0.),
                    linear_color_stop(rgb(color), 1.),
                )),
        );
    }
    let label = if peak > 0. {
        format!("Clip {peak:+.1} dB")
    } else if peak.is_finite() {
        format!("{peak:.1} dBFS")
    } else {
        "Silent".into()
    };
    let bars = bars.relative().when_some(playhead, |b, progress| {
        b.child(
            div()
                .absolute()
                .top_0()
                .left(relative(progress))
                .h_full()
                .w(px(2.))
                .bg(white()),
        )
    });
    h_flex().flex_1().min_w_0().gap_2().child(bars).child(
        caption(label)
            .w(px(82.))
            .flex_shrink_0()
            .text_right()
            .when(peak > 0., |c| c.text_color(rgb(0xff8282))),
    )
}

impl Player {
    fn line_mask(&self) -> usize {
        if self.balance_lines == 0 {
            (1 << (2 + self.library.outputs.len())) - 1
        } else {
            self.balance_lines
        }
    }
    pub(super) fn sync_trims(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.balancing {
            return;
        }
        let Some(list) = self.library.lists.iter().find(|l| l.id == self.list) else {
            return;
        };
        let mask = self.line_mask();
        let mut next = HashMap::new();
        for t in &list.sets {
            for (line, path) in t.paths().enumerate() {
                if mask & (1 << line) == 0 || path.is_empty() {
                    continue;
                }
                let key = format!("{}:{}:{line}", list.id, t.id);
                let db = t.gains.get(line).copied().unwrap_or(0.);
                let slider = if let Some(slider) = self.trims.remove(&key) {
                    if !self.trim_tasks.contains_key(&key)
                        && (slider.read(cx).value().start() - db).abs() > 0.01
                    {
                        slider.update(cx, |s, cx| s.set_value(db, w, cx));
                    }
                    slider
                } else {
                    let slider = cx.new(|_| {
                        SliderState::new()
                            .min(-36.)
                            .max(12.)
                            .step(0.1)
                            .default_value(db)
                    });
                    let (id, playlist, task_id) = (t.id.clone(), list.id.clone(), key.clone());
                    cx.subscribe(&slider, move |this, _, SliderEvent::Change(value), cx| {
                        let db = value.start();
                        let cmd =
                            json!({"op":"gain","playlist":playlist,"id":id,"line":line,"db":db});
                        let k = task_id.clone();
                        let task = cx.spawn(async move |this, cx| {
                            Timer::after(Duration::from_millis(80)).await;
                            let _ = this.update(cx, |this, _| {
                                this.send(cmd);
                                this.trim_tasks.remove(&k);
                            });
                        });
                        this.trim_tasks.insert(task_id.clone(), task);
                        cx.notify()
                    })
                    .detach();
                    slider
                };
                next.insert(key, slider);
            }
        }
        self.trims = next;
    }

    pub(super) fn balancer(
        &self,
        list: &Playlist,
        query: &str,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let busy = !self.state.balance.is_empty();
        let current = &self.state.balance_job;
        let here = busy && current.playlist == list.id;
        let disabled =
            busy || self.state.playing || self.state.loading || !self.trim_tasks.is_empty();
        let mask = self.line_mask();
        let compact = width < 715.;
        let mut filters = h_flex().flex_wrap().gap_1().child(
            Button::new("all-lines")
                .small()
                .h(px(32.))
                .rounded(px(8.))
                .label("All Lines")
                .when(self.balance_lines == 0, |b| {
                    b.custom(tonal(cx)).icon(IconName::Check)
                })
                .when(self.balance_lines != 0, |b| b.outline())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.balance_lines = 0;
                    cx.notify()
                })),
        );
        for i in 0..2 + self.library.outputs.len() {
            let bit = 1 << i;
            filters = filters.child(
                Button::new(("filter", i))
                    .small()
                    .h(px(32.))
                    .rounded(px(8.))
                    .label(format!("Line {}", i + 1))
                    .tooltip(route(i))
                    .when(self.balance_lines & bit != 0, |b| {
                        b.custom(tonal(cx)).icon(IconName::Check)
                    })
                    .when(self.balance_lines & bit == 0, |b| b.outline())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.balance_lines ^= bit;
                        cx.notify()
                    })),
            );
        }
        let output = self.test_output;
        let targets = std::iter::once(&self.library.endpoint)
            .chain(&self.library.outputs)
            .enumerate()
            .map(|(i, id)| {
                let device = self.library.devices.iter().find(|d| &d.id == id);
                (i + 1, device.map(|d| d.name.clone()))
            })
            .collect::<Vec<_>>();
        let view = cx.weak_entity();
        let has_output = targets
            .iter()
            .any(|(n, device)| *n == output && device.is_some());
        let target = Button::new("test-output")
            .small()
            .outline()
            .h(px(32.))
            .label(format!("Test on Line {} · {}", output + 1, route(output)))
            .icon(IconName::ChevronDown)
            .disabled(busy)
            .tooltip("Choose where Test, Loudest and Quietest play")
            .dropdown_menu(move |mut menu, _, _| {
                for (n, device) in &targets {
                    let n = *n;
                    let view = view.clone();
                    let name = device.as_deref().unwrap_or("Set device in Settings");
                    menu = menu.item(
                        Item::new(format!("Line {} · {name}", n + 1))
                            .checked(n == output)
                            .disabled(device.is_none())
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.test_output = n;
                                    cx.notify()
                                });
                            }),
                    );
                }
                menu
            });
        let measure = json!({"op":"balance","mode":"measure","playlist":list.id,"lines":mask});
        let analyze = Button::new("analyze-all")
            .small()
            .h(px(32.))
            .outline()
            .label("Analyze All")
            .disabled(disabled || self.trims.is_empty() || !query.is_empty())
            .tooltip("Measure selected lines across this playlist without changing gain")
            .on_click(cx.listener(move |this, _, _, _| this.send(measure.clone())));
        let batch = json!({"op":"balance","mode":"auto","playlist":list.id,"lines":mask});
        let tx = self.tx.clone();
        let name = list.name.clone();
        let scope = if self.balance_lines == 0 {
            "all lines".to_owned()
        } else {
            format!(
                "lines {}",
                (0..2 + self.library.outputs.len())
                    .filter(|i| mask & (1 << i) != 0)
                    .map(|i| (i + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let batch_btn=Button::new("auto-playlist").small().h(px(32.)).primary().label("Auto-Balance Playlist")
            .disabled(disabled||self.trims.is_empty()||!query.is_empty())
            .on_click(move|_,w,cx|{
                let (cmd,tx,scope,name)=(batch.clone(),tx.clone(),scope.clone(),name.clone());
                w.open_dialog(cx,move|d,_,_|{
                    let (cmd,tx)=(cmd.clone(),tx.clone());
                    d.title("Balance entire playlist?").confirm()
                        .button_props(gpui_component::dialog::DialogButtonProps::default().ok_text("Balance Playlist"))
                        .child(format!("Replace gain settings for {scope} in every set in “{name}”? Other playlists keep their settings."))
                        .on_ok(move|_,_,_|tx.send(cmd.clone()).is_ok())
                });
            });
        let cancel = |id: &'static str, label: &'static str| {
            Button::new(id)
                .small()
                .h(px(32.))
                .danger()
                .label(label)
                .on_click(cx.listener(|this, _, _, _| this.send(json!({"op":"stopBalance"}))))
        };
        let analyze = if here && current.id.is_empty() && current.mode == "measure" {
            cancel("analyze-all", "Cancel")
        } else {
            analyze
        };
        let batch_btn = if here && current.id.is_empty() && current.mode == "auto" {
            cancel("auto-playlist", "Cancel Auto-Balance")
        } else {
            batch_btn
        };
        let mut body = v_flex()
            .w_full()
            .px_3()
            .pb_3()
            .gap_3()
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(filters)
                    .child(h_flex().gap_2().child(analyze).child(batch_btn)),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_3()
                    .child(target)
                    .child(caption(if current.preview() {
                        "Adjust gain while listening."
                    } else if busy {
                        "Cancel below to stop processing."
                    } else if self.state.playing {
                        "Pause to analyze or test. Gain changes are live."
                    } else if !has_output {
                        "Choose a test device in Settings."
                    } else if !query.is_empty() {
                        "Clear search to use playlist actions."
                    } else {
                        "Gain changes save automatically."
                    }))
                    .when(width > 790., |r| {
                        r.child(div().flex_1())
                            .child(caption("Peak"))
                            .child(caption("Normal").text_color(rgb(0x88e69e)))
                            .child(caption("High").text_color(rgb(0xffdc76)))
                            .child(caption("Clip").text_color(rgb(0xff8282)))
                    }),
            );
        let mut shown = 0;
        for (i, t) in list.sets.iter().enumerate() {
            if !matches_query(t, query) {
                continue;
            }
            shown += 1;
            let active = here && current.id == t.id;
            let job = |mode: &'static str, title: &'static str, lines: usize| {
                let preview = matches!(mode, "test" | "quiet" | "loud");
                let running =
                    active && mode == current.mode && (!preview || lines == 1 << current.line);
                let width = match mode {
                    "test" => 60.,
                    "loud" | "quiet" => 76.,
                    "measure" => 78.,
                    _ if compact => 110.,
                    _ => 136.,
                };
                if running {
                    return cancel(mode, if preview { "Stop" } else { "Cancel" })
                        .h(px(30.))
                        .w(px(width));
                }
                let cmd = json!({"op":"balance","playlist":list.id,"id":t.id,"lines":lines,"mode":mode,"output":output});
                Button::new(mode)
                    .small()
                    .h(px(30.))
                    .w(px(width))
                    .when(mode == "auto", |b| b.custom(tonal(cx)))
                    .when(mode == "measure", |b| b.outline())
                    .when(mode == "test", |b| b.custom(tonal(cx)))
                    .when(mode == "quiet" || mode == "loud", |b| {
                        b.custom(tab(cx, true))
                    })
                    .label(title)
                    .disabled(
                        disabled
                            || (preview && !has_output)
                            || !t
                                .paths()
                                .enumerate()
                                .any(|(n, p)| !p.is_empty() && lines & (1 << n) != 0),
                    )
                    .when(!busy, |b| {
                        b.tooltip(match mode {
                            "auto" => "Set visible lines to −18 dB RMS with peak protection",
                            "measure" => "Measure this set without changing gain",
                            "test" => "Listen to this line alone",
                            _ => "Preview three seconds on the selected test output",
                        })
                    })
                    .on_click(cx.listener(move |this, _, _, _| this.send(cmd.clone())))
            };
            let mut card = v_flex()
                .id(("mix", i))
                .map(|r| self.drop_target(r, list, t, i))
                .w_full()
                .flex_shrink_0()
                .rounded(px(16.))
                .bg(rgb(HIGH))
                .overflow_hidden()
                .child(
                    h_flex()
                        .bg(rgb(HIGHEST))
                        .rounded_t(px(16.))
                        .px_3()
                        .py_2()
                        .gap_2()
                        .child(self.grip(list, t, i, false))
                        .child(caption(format!("{:02}", i + 1)))
                        .child(
                            self.drag_source(
                                cell(t.name.clone())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .id("mix-title"),
                                list,
                                t,
                                i,
                                false,
                            ),
                        )
                        .child(job("measure", "Analyze", mask))
                        .child(job(
                            "auto",
                            if compact {
                                "Auto-Balance"
                            } else {
                                "Auto-Balance Set"
                            },
                            mask,
                        )),
                );
            let mut assigned = false;
            for (line, path) in t.paths().enumerate() {
                let key = format!("{}:{}:{line}", list.id, t.id);
                let Some(slider) = self.trims.get(&key) else {
                    continue;
                };
                assigned = true;
                let testing = active && current.preview() && current.line == line;
                let locked = busy && !(testing && current.duration > 0);
                let db = slider.read(cx).value().start();
                let reset = json!({"op":"gain","playlist":list.id,"id":t.id,"line":line,"db":0});
                let filename = path
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                let label = h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                        "Line {} · {}",
                        line + 1,
                        route(line)
                    )))
                    .child(cell(filename).text_color(rgb(MUTED)).id("file").tooltip({
                        let path = path.clone();
                        move |w, cx| Tooltip::new(editor::filename(&path).to_owned()).build(w, cx)
                    }));
                let previews = h_flex()
                    .gap_1()
                    .child(job("test", "Test", 1 << line))
                    .child(job("loud", "Loudest", 1 << line))
                    .child(job("quiet", "Quietest", 1 << line));
                let gain = h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(caption("Gain"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Slider::new(slider).disabled(locked)),
                    )
                    .child(fixed(66., format!("{db:+.1} dB")).text_right())
                    .child(
                        Button::new("reset")
                            .small()
                            .ghost()
                            .label("Reset")
                            .tooltip("Reset to 0 dB")
                            .disabled(locked || db == 0. || self.trim_tasks.contains_key(&key))
                            .on_click(cx.listener(move |this, _, _, _| this.send(reset.clone()))),
                    );
                let mut row = v_flex()
                    .id(("mix-line", line))
                    .flex_shrink_0()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .text_size(px(13.))
                    .border_t_1()
                    .border_color(rgb(RULE))
                    .when(testing, |r| r.bg(cx.theme().primary.opacity(0.09)));
                row = if width < 540. {
                    row.child(h_flex().child(label)).child(previews)
                } else {
                    row.child(h_flex().gap_2().child(label).child(previews))
                };
                if let Some(peaks) = self.graphs.get(path) {
                    let progress = (testing && current.mode == "test" && current.duration > 0)
                        .then(|| current.position as f32 / current.duration as f32);
                    let chart = graph(peaks, db, progress);
                    if compact {
                        row = row
                            .child(chart.h(px(32.)).flex_none())
                            .child(gain.flex_none())
                    } else {
                        row = row.child(h_flex().gap_5().child(chart).child(gain))
                    }
                } else if !compact {
                    row = row.child(
                        h_flex()
                            .gap_5()
                            .child(
                                caption("Analyze to see peak levels")
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(30.))
                                    .line_height(px(30.)),
                            )
                            .child(gain),
                    )
                } else {
                    row = row.child(gain.flex_none())
                }
                card = card.child(row);
            }
            if !assigned {
                card = card.child(caption("No files on the selected lines.").p_3())
            }
            body = body.child(card);
        }
        if shown == 0 {
            body = body.child(
                caption(if query.is_empty() {
                    "Add a set to start balancing."
                } else {
                    "No matching sets."
                })
                .p_3(),
            )
        }
        body
    }
}
