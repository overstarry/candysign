use super::*;
use crate::design::well;
use gpui_kit::component::{
    input::InputEvent,
    slider::{Slider, SliderEvent, SliderState},
};

pub(super) struct AllocationField {
    edit: Entity<InputState>,
    slider: Entity<SliderState>,
    _links: [Subscription; 2],
}

impl AllocationField {
    pub(super) fn new(
        max: u32,
        initial: u32,
        window: &mut Window,
        cx: &mut Context<Console>,
    ) -> Self {
        let edit = cx.new(|cx| InputState::new(window, cx).default_value(initial.to_string()));
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(max as f32)
                .step(1.)
                .default_value(initial as f32)
        });
        let to_input = cx.subscribe_in(&slider, window, {
            let edit = edit.clone();
            move |_, _, event: &SliderEvent, window, cx| {
                if let SliderEvent::Change(v) = event {
                    edit.update(cx, |input, cx| {
                        input.set_value(v.start().round().to_string(), window, cx)
                    });
                    cx.notify();
                }
            }
        });
        let to_slider = cx.subscribe_in(&edit, window, {
            let slider = slider.clone();
            move |_, edit, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Change) {
                    if let Ok(n) = edit.read(cx).value().trim().parse::<u32>()
                        && n <= max
                    {
                        slider.update(cx, |s, cx| s.set_value(n as f32, window, cx));
                    }
                    cx.notify();
                }
            }
        });
        Self {
            edit,
            slider,
            _links: [to_input, to_slider],
        }
    }

    fn set(&self, v: u32, win: &mut Window, cx: &mut Context<Console>) {
        self.edit
            .update(cx, |i, cx| i.set_value(v.to_string(), win, cx));
        self.slider
            .update(cx, |s, cx| s.set_value(v as f32, win, cx));
    }
}

impl Console {
    fn offer(&mut self, cmd: Control, cx: &mut Context<Self>) {
        let l = &self.desktop.read(cx).live;
        let Some(facts) = &l.facts else { return };
        let Ok((name, _)) = cmd.request(facts) else {
            self.note(cx, "配额无效，请检查单口和总上限 / Invalid allocation");
            return;
        };
        if !l.online() || !l.tools.contains(name) || l.pending != 0 {
            self.note(
                cx,
                "数据已过期、设备忙或不支持此操作 / Unavailable or stale",
            );
            return;
        }
        self.approval = Some(Approval {
            key: l.key.clone(),
            action: cmd,
            before: l.snapshot.clone().unwrap(),
            epoch: l.epoch(),
        });
        self.note(cx, "");
    }

    fn command(
        &self,
        cmd: Control,
        label: String,
        l: &Monitor,
        f: &Facts,
        cx: &Context<Self>,
    ) -> Button {
        let supported = cmd.request(f).is_ok_and(|(name, _)| l.tools.contains(name));
        let selected = l.snapshot.as_ref().is_some_and(|s| cmd.confirmed(s, s));
        btn(cx, format!("action-{cmd:?}"), label, move |this, _, cx| {
            this.offer(cmd.clone(), cx)
        })
        .disabled(!supported || !l.online() || l.pending != 0)
        .selected(selected)
    }

    pub(super) fn controls(
        &self,
        p: &Palette,
        f: &Facts,
        l: &Monitor,
        s: &Sample,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let t = |zh, eng| tr(en, zh, eng);

        // Safety Review Sheet for pending manual write
        if let Some(a) = &self.approval {
            let valid =
                l.online() && a.before.valid(now()) && a.key == l.key && a.epoch == l.epoch();
            let affects_power = matches!(
                a.action,
                Control::Switch(..)
                    | Control::Strategy(_)
                    | Control::Allocation(_)
                    | Control::Temperature(_)
            );

            let mut review_card = card(p)
                .p(px(18.))
                .gap(px(14.))
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .child(section_header(
                            p,
                            IconName::ShieldAlert,
                            t("确认设备操作", "Review hardware change"),
                            Some(format!("{} · {}", f.product_family, stamp(a.before.time)).into()),
                        ))
                        .child(status_pill(
                            p,
                            if valid { Tone::Warn } else { Tone::Danger },
                            if valid {
                                t("待确认", "Pending approval")
                            } else {
                                t("预览已失效", "Expired")
                            },
                            true,
                        )),
                )
                .child(
                    well(p)
                        .px(px(14.))
                        .py(px(12.))
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .child(a.action.label(f, en)),
                        )
                        .child(tag_pill(
                            p,
                            if a.action.readable() {
                                Tone::Ok
                            } else {
                                Tone::Neutral
                            },
                            if a.action.readable() {
                                t("执行后核对读回", "Verified read-back")
                            } else {
                                t("仅确认受理", "Acceptance only")
                            },
                        )),
                );

            if affects_power {
                review_card = review_card.child(banner(
                    p,
                    Tone::Warn,
                    IconName::TriangleAlert,
                    t(
                        "供电或快充协议可能重新协商，关闭端口将立即中断输出。",
                        "Power or protocols may renegotiate. Switching off cuts output immediately.",
                    ),
                    None,
                ));

                let mut load_list = well(p).v_flex().px(px(12.)).py(px(4.));
                let mut first = true;
                for (i, (spec, pt)) in f.ports.iter().zip(&a.before.ports).enumerate() {
                    if let Control::Switch(ids, _) = &a.action
                        && !ids.contains(&spec.index)
                    {
                        continue;
                    }
                    load_list = load_list.child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .py(px(7.))
                            .when(!first, |this| this.border_t_1().border_color(p.divider))
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(port_badge(
                                        p,
                                        i,
                                        spec.name.clone(),
                                        pt.charging,
                                        pt.connected,
                                    ))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(if pt.connected {
                                                p.ink
                                            } else {
                                                p.ink_muted
                                            })
                                            .child(pt.name(en).to_owned()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .font_features(tnum())
                                    .text_color(if pt.charging { p.brand } else { p.ink_muted })
                                    .child(format!("{} W", device::power(pt.watts()))),
                            ),
                    );
                    first = false;
                }
                review_card = review_card.child(load_list);
            }

            if !a.action.readable() {
                review_card = review_card.child(hint(
                    p,
                    t(
                        "设备未提供此项的直接状态回读接口。下发成功后将分别展示受理结果与实测功率变化。",
                        "Device has no direct read-back for this setting. Acceptance and measured output are shown separately.",
                    ),
                ));
            }

            if !valid {
                review_card = review_card.child(banner(
                    p,
                    Tone::Danger,
                    IconName::CircleAlert,
                    t(
                        "预览已失效，请取消并重新选择。",
                        "Preview expired. Cancel and review again.",
                    ),
                    None,
                ));
            }

            return stack().child(
                review_card.child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .pt(px(8.))
                        .border_t_1()
                        .border_color(p.divider)
                        .child(btn(cx, "cancel", t("取消", "Cancel"), |this, _, _| {
                            this.approval = None
                        }))
                        .child(
                            row()
                                .child(
                                    btn(
                                        cx,
                                        "add-to-scene",
                                        t("加入场景草稿", "Add to draft"),
                                        |this, _, cx| {
                                            if let Some(a) = this.approval.take() {
                                                this.editor.draft.push(a.action);
                                                this.navigate(Page::Scenes, cx);
                                            }
                                        },
                                    )
                                    .icon(IconName::Plus)
                                    .disabled(!valid || self.editor.draft.len() >= 16),
                                )
                                .child(
                                    btn(
                                        cx,
                                        "apply",
                                        t("确认执行一次", "Confirm once"),
                                        |this, _, cx| {
                                            let Some(a) = this.approval.take() else {
                                                return;
                                            };
                                            let m = &this.desktop.read(cx).live;
                                            if m.pending == 0
                                                && m.online()
                                                && a.epoch == m.epoch()
                                                && a.before.valid(now())
                                            {
                                                this.send(cx, Request::Write(Box::new(a)));
                                            } else {
                                                this.note(cx, "预览已失效 / Preview expired");
                                            }
                                        },
                                    )
                                    .primary()
                                    .disabled(!valid || l.pending != 0),
                                ),
                        ),
                ),
            );
        }

        let command = |a: Control, label: String| self.command(a, label, l, f, cx);

        // Status Screen (CoCan Mirror) Page
        if self.page == Page::Display {
            let disp = s.display.as_ref();
            let level = disp.map(|d| d.level.as_str()).unwrap_or("—");
            let mode_str = disp.and_then(|d| d.display_mode.as_deref()).unwrap_or("—");
            let idle_str = disp.and_then(|d| d.idle_display.as_deref()).unwrap_or("—");
            let chime_on = disp.and_then(|d| d.hourly_chime);

            let oled_glow = match level {
                "高" => 1.0,
                "中" => 0.82,
                "低" => 0.55,
                "关" => 0.18,
                _ => 0.65,
            };

            // Hardware OLED Mirror Preview Bezel
            let oled_preview = card(p)
                .p(px(16.))
                .gap(px(12.))
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .child(section_header(
                            p,
                            IconName::Monitor,
                            t("CoCan Mirror 状态屏预览", "On-device OLED preview"),
                            Some(
                                t(
                                    "反映最近一次读取的机身屏幕配置",
                                    "Reflects the latest read on-device display config",
                                )
                                .into(),
                            ),
                        ))
                        .child(tag_pill(p, Tone::Neutral, f.product_family.clone())),
                )
                .child(
                    div()
                        .w_full()
                        .rounded(px(14.))
                        .bg(rgb(0x0D0C0B))
                        .border_1()
                        .border_color(rgb(0x2E2A26))
                        .px(px(20.))
                        .py(px(16.))
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .child(
                            div()
                                .v_flex()
                                .gap(px(4.))
                                .opacity(oled_glow)
                                .child(
                                    div()
                                        .h_flex()
                                        .items_baseline()
                                        .gap(px(4.))
                                        .font_features(tnum())
                                        .child(
                                            div()
                                                .text_3xl()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xFB923C))
                                                .child(device::power(s.total())),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(0xA8A29E))
                                                .child("W"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(0xD6D3D1))
                                        .child(format!("{mode_str} · {idle_str}")),
                                ),
                        )
                        .child(
                            div()
                                .v_flex()
                                .items_end()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .h_flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_xs()
                                        .text_color(rgb(0xF5F5F4))
                                        .child(
                                            Icon::new(IconName::Sun)
                                                .size(px(13.))
                                                .text_color(rgb(0xFB923C)),
                                        )
                                        .child(format!("{} · {level}", t("亮度", "Brightness"))),
                                )
                                .when_some(chime_on, |this, on| {
                                    this.child(
                                        div()
                                            .h_flex()
                                            .items_center()
                                            .gap(px(5.))
                                            .text_xs()
                                            .text_color(if on {
                                                rgb(0x34D399)
                                            } else {
                                                rgb(0x78716C)
                                            })
                                            .child(Icon::new(IconName::Bell).size(px(12.)))
                                            .child(if on {
                                                t("整点报时 · 开", "Chime · On")
                                            } else {
                                                t("整点报时 · 关", "Chime · Off")
                                            }),
                                    )
                                }),
                        ),
                );

            let group = |opts: &[&str], action: fn(String) -> Control| {
                opts.iter().fold(row(), |r, label| {
                    r.child(command(action(label.to_string()), label.to_string()))
                })
            };

            let mut settings_card = card(p).p(px(16.)).gap(px(14.)).child(
                div()
                    .v_flex()
                    .gap(px(8.))
                    .child(section_header(
                        p,
                        IconName::Sun,
                        t("状态屏亮度", "Screen brightness"),
                        None,
                    ))
                    .child(group(&device::LEVELS, Control::Brightness)),
            );

            if f.mirror() {
                settings_card = settings_card
                    .child(
                        div()
                            .v_flex()
                            .pt(px(12.))
                            .border_t_1()
                            .border_color(p.divider)
                            .gap(px(8.))
                            .child(section_header(
                                p,
                                IconName::Sparkles,
                                t("屏显优先模式", "Display priority"),
                                None,
                            ))
                            .child(group(&device::MODES, Control::Mode)),
                    )
                    .child(
                        div()
                            .v_flex()
                            .pt(px(12.))
                            .border_t_1()
                            .border_color(p.divider)
                            .gap(px(8.))
                            .child(section_header(
                                p,
                                IconName::Layers,
                                t("待机动画内容", "Idle screen visual"),
                                None,
                            ))
                            .child(group(&device::IDLE, Control::Idle)),
                    )
                    .child(
                        div()
                            .v_flex()
                            .pt(px(12.))
                            .border_t_1()
                            .border_color(p.divider)
                            .gap(px(8.))
                            .child(section_header(
                                p,
                                IconName::Bell,
                                t("整点报时", "Hourly chime"),
                                Some(
                                    t(
                                        "修改报时后将同步核对待机显示内容。",
                                        "Idle display is also verified after updating chime.",
                                    )
                                    .into(),
                                ),
                            ))
                            .child(
                                row()
                                    .child(command(
                                        Control::Chime(true),
                                        t("开启", "On").to_string(),
                                    ))
                                    .child(command(
                                        Control::Chime(false),
                                        t("关闭", "Off").to_string(),
                                    )),
                            ),
                    );
            }

            let mut out = stack().child(oled_preview).child(settings_card);
            if s.display.is_none() {
                out = out.child(banner(
                    p,
                    Tone::Warn,
                    IconName::TriangleAlert,
                    t("当前屏幕配置读取失败", "Display settings unavailable"),
                    None,
                ));
            }
            return out;
        }

        // Power Control Page
        let mut switches = row();
        for (i, spec) in f.ports.iter().enumerate() {
            let id = spec.index;
            let watts = s.ports.get(i).map_or(0., device::Port::watts);
            let label = if watts > 0.05 {
                format!("{} · {} W", spec.name, device::power(watts))
            } else {
                spec.name.clone()
            };
            switches = switches.child(
                btn(cx, ("select", id), label, move |this, _, _| {
                    if !this.selected.insert(id) {
                        this.selected.remove(&id);
                    }
                })
                .selected(self.selected.contains(&id)),
            );
        }
        let ids = self.selected.iter().copied().collect::<Vec<_>>();
        let power_actions = row()
            .child(
                command(
                    Control::Switch(ids.clone(), true),
                    t("开启选中端口", "Turn on").into(),
                )
                .icon(IconName::Power),
            )
            .child(
                command(
                    Control::Switch(ids, false),
                    t("关闭选中端口", "Turn off").into(),
                )
                .icon(IconName::PowerOff),
            );

        let port_switch_card = card(p)
            .p(px(13.))
            .gap(px(9.))
            .child(section_header(
                p,
                IconName::Power,
                t("端口供电通断", "Port power switches"),
                Some(
                    t(
                        "先选目标端口再执行通断；充电状态无法证明物理开关通断。",
                        "Select target ports first. Charging state cannot confirm switch state.",
                    )
                    .into(),
                ),
            ))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(switches)
                    .child(power_actions),
            );

        // Strategy + Temperature cleanly combined into a compact 2-section card
        let mut strategy_row = row();
        for (n, zh, eng) in device::STRATEGIES {
            strategy_row = strategy_row.child(command(
                Control::Strategy(n),
                format!("{} ({n})", t(zh, eng)),
            ));
        }

        let policy_card = card(p)
            .p(px(13.))
            .gap(px(10.))
            .child(
                div()
                    .v_flex()
                    .gap(px(7.))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(section_header(
                                p,
                                IconName::SlidersHorizontal,
                                t("全局充电策略", "Charging strategy"),
                                Some(
                                    t(
                                        "设备不支持当前策略回读，下发后仅确认受理。",
                                        "Current strategy is write-only; writes report acceptance.",
                                    )
                                    .into(),
                                ),
                            ))
                            .child(tag_pill(p, Tone::Neutral, t("单向写入", "Write-only"))),
                    )
                    .child(strategy_row),
            )
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(p.divider)
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(section_header(
                                p,
                                IconName::Thermometer,
                                t("温控偏好", "Thermal preference"),
                                None,
                            ))
                            .children(s.temperature.map(|mode| {
                                tag_pill(
                                    p,
                                    if mode == 0 { Tone::Brand } else { Tone::Info },
                                    if mode == 0 {
                                        t("当前：功率优先", "Active: Power")
                                    } else {
                                        t("当前：温度优先", "Active: Thermal")
                                    },
                                )
                            })),
                    )
                    .child(
                        row()
                            .child(
                                command(
                                    Control::Temperature(0),
                                    t("功率优先 (0)", "Power priority (0)").into(),
                                )
                                .icon(IconName::Zap),
                            )
                            .child(
                                command(
                                    Control::Temperature(1),
                                    t("温度优先 (1)", "Temperature priority (1)").into(),
                                )
                                .icon(IconName::Thermometer),
                            ),
                    ),
            );

        // Temporary Power Allocation Card with LIVE visual 160W budget bar
        let cap = f.max_power_budget;
        let values = self
            .allocations
            .iter()
            .map(|field| field.edit.read(cx).value().trim().parse::<u32>().ok())
            .collect::<Option<Vec<_>>>();
        let valid = values
            .as_ref()
            .is_some_and(|v| Control::Allocation(v.clone()).request(f).is_ok());

        let draft_segments: Vec<(usize, f64)> = values
            .as_ref()
            .map(|v| {
                v.iter()
                    .enumerate()
                    .map(|(i, &w)| (i, f64::from(w)))
                    .collect()
            })
            .unwrap_or_default();

        let (summary_text, summary_tone) = if let Some(ref v) = values {
            let total = v.iter().map(|w| i64::from(*w)).sum::<i64>();
            let remaining = i64::from(cap) - total;
            let tone = if !valid {
                Tone::Danger
            } else if remaining == 0 {
                Tone::Ok
            } else {
                Tone::Brand
            };
            (
                format!(
                    "{} {total} / {cap} W · {} {remaining} W",
                    t("合计", "Total"),
                    t("剩余", "Remaining")
                ),
                tone,
            )
        } else {
            (
                t("请输入整数瓦数", "Enter whole watts").into(),
                Tone::Danger,
            )
        };

        let mut allocation_grid = div().h_flex().flex_wrap().gap(px(8.)).w_full();
        for (i, spec) in f.ports.iter().enumerate() {
            let val = values.as_ref().and_then(|v| v.get(i).copied());
            let is_off = val == Some(0);
            let ch = p.port_color(i);
            allocation_grid = allocation_grid.child(
                well(p)
                    .v_flex()
                    .flex_1()
                    .min_w(px(96.))
                    .p(px(8.))
                    .gap(px(6.))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(
                                        div().w(px(6.)).h(px(6.)).rounded(px(999.)).bg(if is_off {
                                            p.ink_muted
                                        } else {
                                            ch
                                        }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink)
                                            .child(spec.name.clone()),
                                    ),
                            )
                            .child(if is_off {
                                tag_pill(p, Tone::Danger, t("关口", "OFF"))
                            } else {
                                div()
                                    .text_xs()
                                    .font_features(tnum())
                                    .text_color(p.ink_muted)
                                    .child(format!("≤{}W", spec.power))
                            }),
                    )
                    .child(
                        Input::new(&self.allocations[i].edit)
                            .id(("watts", i))
                            .aria_label(format!("{} W", spec.name))
                            .small(),
                    )
                    .child(Slider::new(&self.allocations[i].slider)),
            );
        }

        let saved = l
            .prefs
            .allocations
            .get(&l.key)
            .cloned()
            .filter(|v| Control::Allocation(v.clone()).request(f).is_ok());

        let split = btn(
            cx,
            "divide",
            t("均分", "Split evenly"),
            move |this, win, cx| {
                let value = cap / this.allocations.len() as u32;
                for field in &this.allocations {
                    field.set(value, win, cx)
                }
            },
        );
        let draft = values.clone();
        let save = btn(
            cx,
            "save-draft",
            t("保存草案", "Save draft"),
            move |this, _, cx| {
                if let Some(v) = draft.clone() {
                    this.prefs(cx, |d| {
                        d.live.prefs.allocations.insert(d.live.key.clone(), v);
                    });
                }
            },
        )
        .disabled(!valid);
        let has_saved = saved.is_some();
        let restore = btn(
            cx,
            "restore-draft",
            t("载入草案", "Load draft"),
            move |this, win, cx| {
                if let Some(v) = &saved {
                    for (field, value) in this.allocations.iter().zip(v) {
                        field.set(*value, win, cx)
                    }
                }
            },
        )
        .disabled(!has_saved);
        let review = btn(
            cx,
            "check-allocation",
            t("检查配额与影响", "Review allocation"),
            move |this, _, cx| {
                if let Some(v) = values.clone() {
                    this.offer(Control::Allocation(v), cx)
                }
            },
        )
        .primary()
        .disabled(
            !valid
                || l.pending > 0
                || !l.online()
                || !l.tools.contains("set_port_power_allocation"),
        );

        let instructions = t(
            "本地草案，确认前不下发。整瓦分配，非零至少 18 W，0 W 关口。",
            "Draft only until confirmed. Whole watts, ≥ 18 W active, 0 W off.",
        );

        let allocation_card = card(p)
            .p(px(13.))
            .gap(px(10.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_start()
                    .justify_between()
                    .gap(px(8.))
                    .child(section_header(
                        p,
                        IconName::Gauge,
                        t("临时功率配额", "Temporary power budget"),
                        Some(instructions.into()),
                    ))
                    .child(status_pill(p, summary_tone, summary_text, !valid)),
            )
            .child(power_bus_bar(p, draft_segments, f64::from(cap.max(1)), 9.))
            .child(allocation_grid)
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(p.divider)
                    .child(row().child(split).child(save).child(restore))
                    .child(review),
            );

        stack()
            .child(port_switch_card)
            .child(policy_card)
            .child(allocation_card)
    }
}
