use super::*;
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
        f: &Facts,
        l: &Monitor,
        s: &Sample,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let t = |zh, eng| tr(en, zh, eng);
        if let Some(a) = &self.approval {
            let valid =
                l.online() && a.before.valid(now()) && a.key == l.key && a.epoch == l.epoch();
            let mut block = stack()
                .child(heading(t("确认设备操作", "Review change")))
                .child(div().text_lg().child(a.action.label(f, en)))
                .child(hint(
                    cx,
                    format!("{} · {}", f.product_family, stamp(a.before.time)),
                ));
            if matches!(
                a.action,
                Control::Switch(..)
                    | Control::Strategy(_)
                    | Control::Allocation(_)
                    | Control::Temperature(_)
            ) {
                block = block.child(heading(t(
                    "供电或协议可能变化，关口会中断供电。",
                    "Power may renegotiate. Switching off interrupts output.",
                )));
                for (spec, p) in f.ports.iter().zip(&a.before.ports) {
                    if let Control::Switch(ids, _) = &a.action
                        && !ids.contains(&spec.index)
                    {
                        continue;
                    }
                    block = block.child(line(
                        cx,
                        format!("{} · {}", spec.name, p.name(en)),
                        format!("{} W", device::power(p.watts())),
                    ));
                }
            }
            if !a.action.readable() {
                block=block.child(hint(cx,t("设备未提供直接状态查询。成功后显示受理结果及输出变化。","No direct state query. Acceptance and measured output are reported separately.")))
            }
            if !valid {
                block = block.child(heading(t(
                    "预览已失效，请取消并重新选择。",
                    "Preview expired. Cancel and review again.",
                )))
            }
            return block.child(
                row()
                    .child(btn(cx, "cancel", t("取消", "Cancel"), |this, _, _| {
                        this.approval = None
                    }))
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
            );
        }
        let command = |a: Control, label: String| self.command(a, label, l, f, cx);
        if self.page == Page::Display {
            let mut block = stack().child(heading(t("状态屏亮度", "Brightness")));
            let group = |opts: &[&str], action: fn(String) -> Control| {
                opts.iter().fold(row(), |r, label| {
                    r.child(command(action(label.to_string()), label.to_string()))
                })
            };
            block = block.child(group(&device::LEVELS, Control::Brightness));
            if f.mirror() {
                block = block
                    .child(heading(t("屏显模式", "Display priority")))
                    .child(group(&device::MODES, Control::Mode))
                    .child(heading(t("待机显示", "Idle display")))
                    .child(group(&device::IDLE, Control::Idle))
                    .child(heading(t("整点报时", "Hourly chime")))
                    .child(
                        row()
                            .child(command(Control::Chime(true), t("开启", "On").to_string()))
                            .child(command(Control::Chime(false), t("关闭", "Off").to_string())),
                    )
                    .child(hint(
                        cx,
                        t(
                            "修改报时后同步核对待机内容。",
                            "Idle display is also checked after changing the chime.",
                        ),
                    ));
            }
            if s.display.is_none() {
                block = block.child(hint(
                    cx,
                    t("当前屏幕配置读取失败", "Display settings unavailable"),
                ))
            }
            return block;
        }

        let mut switches = row();
        for spec in &f.ports {
            let id = spec.index;
            switches = switches.child(
                btn(cx, ("select", id), spec.name.clone(), move |this, _, _| {
                    if !this.selected.insert(id) {
                        this.selected.remove(&id);
                    }
                })
                .selected(self.selected.contains(&id)),
            );
        }
        let ids = self.selected.iter().copied().collect::<Vec<_>>();
        let mut strategy = row();
        for (n, zh, eng) in device::STRATEGIES {
            strategy = strategy.child(command(
                Control::Strategy(n),
                format!("{} ({n})", t(zh, eng)),
            ));
        }
        let mut allocation = row();
        for (i, spec) in f.ports.iter().enumerate() {
            allocation = allocation.child(
                div()
                    .v_flex()
                    .w(px(89.))
                    .gap_1()
                    .child(spec.name.clone())
                    .child(
                        Input::new(&self.allocations[i].edit)
                            .id(("watts", i))
                            .aria_label(format!("{} W", spec.name))
                            .small(),
                    )
                    .child(Slider::new(&self.allocations[i].slider))
                    .child(hint(cx, format!("≤ {} W", spec.power))),
            );
        }
        let cap = f.max_power_budget;
        let values = self
            .allocations
            .iter()
            .map(|field| field.edit.read(cx).value().trim().parse::<u32>().ok())
            .collect::<Option<Vec<_>>>();
        let valid = values
            .as_ref()
            .is_some_and(|v| Control::Allocation(v.clone()).request(f).is_ok());
        let summary = if let Some(ref v) = values {
            let total = v.iter().map(|w| i64::from(*w)).sum::<i64>();
            let remaining = i64::from(cap) - total;
            format!(
                "{} {total} / {cap} W · {} {remaining} W",
                t("合计", "Total"),
                t("剩余", "Remaining")
            )
        } else {
            t("请输入整数瓦数", "Enter whole watts").into()
        };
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
        let power = row()
            .child(command(
                Control::Switch(ids.clone(), true),
                t("开启选中端口", "Turn on").into(),
            ))
            .child(command(
                Control::Switch(ids, false),
                t("关闭选中端口", "Turn off").into(),
            ));
        let temperature = row()
            .child(command(
                Control::Temperature(0),
                t("功率优先 (0)", "Power priority (0)").into(),
            ))
            .child(command(
                Control::Temperature(1),
                t("温度优先 (1)", "Temperature priority (1)").into(),
            ));
        let instructions = t(
            "以下是临时配额草案。整瓦分配，非零至少 18 W，0 W 将关闭该口。",
            "Draft only. Assign whole watts, at least 18 W per active port. 0 W switches the port off.",
        );
        stack()
            .child(heading(t("端口供电", "Port power")))
            .child(hint(
                cx,
                t(
                    "选中表示操作目标，充电状态无法证明端口通断。",
                    "Selection targets ports. Charging status cannot confirm switch state.",
                ),
            ))
            .child(row().child(switches).child(power))
            .child(heading(t("全局充电策略", "Charging strategy")))
            .child(strategy)
            .child(hint(
                cx,
                t("当前策略不可直接查询。", "Current strategy is unavailable."),
            ))
            .child(heading(t("温控偏好", "Temperature preference")))
            .child(temperature)
            .child(heading(t("临时功率配额", "Temporary allocation")))
            .child(hint(cx, instructions))
            .child(allocation)
            .child(
                row()
                    .child(summary)
                    .when(!valid, |r| r.child(t("配额无效", "Invalid allocation"))),
            )
            .child(row().child(split).child(save).child(restore).child(review))
    }
}
