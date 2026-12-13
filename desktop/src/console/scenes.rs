use super::*;
use crate::automation::{self, Edit, Profile, Rule, Scene, Trigger};
use crate::design::well;
use crate::service::Run;

pub(super) struct Editor {
    pub draft: Vec<Control>,
    pub review: Option<(Run, Option<usize>)>,
    name: Entity<InputState>,
    device: Entity<InputState>,
    aliases: Vec<Entity<InputState>>,
    time: Entity<InputState>,
    priority: usize,
    trigger: usize,
    port: usize,
    selected: Option<Scene>,
    editing: Option<usize>,
}

impl Editor {
    pub fn new(win: &mut Window, cx: &mut Context<Console>) -> Self {
        Self {
            draft: vec![],
            review: None,
            name: cx.new(|cx| InputState::new(win, cx).placeholder("场景名称 / Scene name")),
            device: cx.new(|cx| InputState::new(win, cx)),
            aliases: vec![],
            time: cx.new(|cx| InputState::new(win, cx).default_value("23:00")),
            priority: 1,
            trigger: 0,
            port: 1,
            selected: None,
            editing: None,
        }
    }

    pub fn load_profile(
        &mut self,
        p: Profile,
        f: Option<&Facts>,
        win: &mut Window,
        cx: &mut Context<Console>,
    ) {
        self.device.update(cx, |v, cx| v.set_value(p.name, win, cx));
        if let Some(f) = f {
            self.priority = f
                .ports
                .iter()
                .position(|pt| pt.name.starts_with('C'))
                .unwrap_or(0);
            self.aliases = (0..f.ports.len())
                .map(|i| {
                    cx.new(|cx| {
                        InputState::new(win, cx)
                            .default_value(p.aliases.get(i).cloned().unwrap_or_default())
                    })
                })
                .collect();
        }
    }

    fn load_rule(&mut self, i: usize, r: &Rule, win: &mut Window, cx: &mut Context<Console>) {
        self.editing = Some(i);
        self.selected = r.scene.clone();
        (self.trigger, self.port) = match r.trigger {
            Trigger::Daily(m) => {
                self.time.update(cx, |v, cx| {
                    v.set_value(format!("{:02}:{:02}", m / 60, m % 60), win, cx)
                });
                (0, 1)
            }
            Trigger::Connected(n) => (1, n),
            Trigger::Low(n) => (2, n),
            Trigger::Protocol(n) => (3, n),
        };
    }
}

fn step_pipeline(p: &Palette, steps: &[Control], f: &Facts, en: bool) -> Div {
    let mut flow = div().h_flex().flex_wrap().items_center().gap(px(5.));
    let mut first = true;
    for step in steps {
        if step.request(f).is_err() {
            continue;
        }
        if !first {
            flow = flow.child(
                Icon::new(IconName::ArrowRight)
                    .size(px(11.))
                    .text_color(p.ink_muted),
            );
        }
        flow = flow.child(tag_pill(p, Tone::Neutral, step.label(f, en)));
        first = false;
    }
    flow
}

impl Console {
    fn edit_profile(&self, edit: Edit, cx: &mut Context<Self>) {
        let l = &self.desktop.read(cx).live;
        if l.pending == 0 {
            let key = l.key.clone();
            self.desktop.update(cx, |d, _| d.live.disarm());
            self.send(cx, Request::Edit(key, edit));
        }
    }

    pub(super) fn devices(&self, p: &Palette, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        let t = |z, e| tr(en, z, e);
        let mut device_card = card(p).p(px(16.)).gap(px(12.)).child(section_header(
            p,
            IconName::Plug,
            t("已保存的充电器", "Saved chargers"),
            Some(
                if l.book.devices.is_empty() {
                    t(
                        "在下方验证 HTTPS MCP 地址后添加第一台设备。",
                        "Verify an HTTPS MCP endpoint below to add your first charger.",
                    )
                } else {
                    t(
                        "仅当前激活的设备持续采集并运行规则；切换前先验证连接并撤销自动授权。",
                        "Only the active charger is monitored. Switching verifies target and revokes automation.",
                    )
                }
                .into(),
            ),
        ));

        if l.book.devices.is_empty() {
            return device_card;
        }

        let mut devices = row();
        for (i, (key, prof)) in l.book.devices.iter().enumerate() {
            let active = *key == l.key;
            let key = key.clone();
            devices = devices.child(
                btn(
                    cx,
                    ("switch-device", i),
                    prof.name.clone(),
                    move |this, _, cx| {
                        this.desktop.update(cx, |d, _| d.live.invalidate());
                        this.send(cx, Request::Switch(key.clone()));
                    },
                )
                .icon(if active {
                    IconName::CircleCheck
                } else {
                    IconName::Plug
                })
                .selected(active)
                .disabled(l.pending > 0 || (active && l.online())),
            );
        }
        device_card = device_card.child(devices);

        if let Some(f) = &l.facts
            && l.profile().is_some()
        {
            let name_bar = div()
                .h_flex()
                .flex_wrap()
                .items_end()
                .gap(px(10.))
                .w_full()
                .child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w(px(200.))
                        .max_w(px(320.))
                        .gap(px(4.))
                        .child(hint(p, t("设备显示名称", "Charger display name")))
                        .child(Input::new(&self.editor.device).small().id("device-name")),
                )
                .child(
                    btn(
                        cx,
                        "save-alias",
                        t("保存名称", "Save names"),
                        |this, _, cx| {
                            let name = this.editor.device.read(cx).value().trim().to_string();
                            let aliases = this
                                .editor
                                .aliases
                                .iter()
                                .map(|a| a.read(cx).value().trim().to_string())
                                .collect();
                            this.edit_profile(Edit::Rename(name, aliases), cx);
                        },
                    )
                    .disabled(l.pending > 0),
                );

            let mut port_aliases = div().h_flex().flex_wrap().gap(px(8.)).w_full();
            for (i, spec) in f.ports.iter().enumerate() {
                port_aliases = port_aliases.child(
                    div()
                        .v_flex()
                        .flex_1()
                        .min_w(px(88.))
                        .gap(px(4.))
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap(px(5.))
                                .child(
                                    div()
                                        .w(px(6.))
                                        .h(px(6.))
                                        .rounded(px(999.))
                                        .bg(p.port_color(i)),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.ink_secondary)
                                        .child(spec.name.clone()),
                                ),
                        )
                        .child(Input::new(&self.editor.aliases[i]).small().id(("alias", i))),
                );
            }

            device_card = device_card.child(
                div()
                    .v_flex()
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(p.divider)
                    .gap(px(10.))
                    .child(heading(
                        p,
                        t("设备名称与端口别名", "Charger & port aliases"),
                    ))
                    .child(name_bar)
                    .child(port_aliases),
            );
        }
        device_card
    }

    fn preview(&mut self, scene: Scene, rule: Option<usize>, cx: &mut Context<Self>) {
        let l = &self.desktop.read(cx).live;
        if !l.online() || l.pending != 0 {
            return;
        }
        self.editor.review = Some((
            Run {
                key: l.key.clone(),
                before: l.snapshot.clone().unwrap(),
                epoch: l.epoch(),
                scene,
                automatic: rule.is_some(),
            },
            rule,
        ));
    }

    pub(super) fn review_scene(
        &self,
        job: &Run,
        index: Option<usize>,
        f: &Facts,
        l: &Monitor,
        en: bool,
        cx: &Context<Self>,
    ) -> (Div, Div) {
        let p = &Palette::of(cx);
        let t = |z, e| tr(en, z, e);
        let valid = job.key == l.key
            && job.epoch == l.epoch()
            && job.before.valid(now())
            && l.online()
            && job.scene.validate(f, &l.tools).is_ok();

        let mut header_card = card(p).p(px(16.)).gap(px(10.)).child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(section_header(
                    p,
                    if index.is_some() {
                        IconName::ShieldAlert
                    } else {
                        IconName::Layers
                    },
                    format!(
                        "{} · {}",
                        if index.is_some() {
                            t("授权自动执行", "Authorize automation")
                        } else {
                            t("预览场景执行", "Review scene")
                        },
                        job.scene.name
                    ),
                    Some(format!("{} · {}", f.product_family, stamp(job.before.time)).into()),
                ))
                .child(status_pill(
                    p,
                    if valid { Tone::Warn } else { Tone::Danger },
                    if valid {
                        t("待确认", "Reviewing")
                    } else {
                        t("已失效", "Expired")
                    },
                    true,
                )),
        );

        if let Some(rule) = index.and_then(|i| l.profile()?.rules.get(i)) {
            header_card = header_card.child(banner(
                p,
                Tone::Warn,
                IconName::Clock,
                rule.trigger.label(f, en),
                Some(
                    t(
                        "触发时将无需再次弹窗确认。仅本次会话的这一条规则可自动执行，休眠、断线、改配置或切换设备后立即失效。",
                        "Runs without re-prompting when triggered. Only this rule for this session; sleep, disconnect, edits, or switching devices revoke it.",
                    )
                    .into(),
                ),
            ));
        }

        // Steps card
        let mut steps_card =
            card(p)
                .p(px(14.))
                .gap(px(6.))
                .child(div().pb(px(4.)).child(section_header(
                    p,
                    IconName::Play,
                    t("将按序下发的步骤", "Steps to execute in order"),
                    None,
                )));
        let mut step_num = 0usize;
        for action in &job.scene.steps {
            if action.request(f).is_err() {
                continue;
            }
            step_num += 1;
            steps_card = steps_card.child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .py(px(7.))
                    .when(step_num > 1, |this| {
                        this.border_t_1().border_color(p.divider)
                    })
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(9.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(20.))
                                    .h(px(20.))
                                    .rounded(px(999.))
                                    .bg(p.brand_soft)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .font_features(tnum())
                                    .text_color(p.brand_strong)
                                    .child(step_num.to_string()),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.ink)
                                    .child(action.label(f, en)),
                            ),
                    )
                    .child(tag_pill(
                        p,
                        if action.readable() {
                            Tone::Ok
                        } else {
                            Tone::Neutral
                        },
                        if action.readable() {
                            t("核对读回", "Read back")
                        } else {
                            t("仅确认受理", "Acceptance only")
                        },
                    )),
            );
        }

        // Current loads card
        let mut loads_card =
            card(p)
                .p(px(14.))
                .gap(px(4.))
                .child(div().pb(px(4.)).child(section_header(
                    p,
                    IconName::Zap,
                    t("当前各端口负载", "Current port loads"),
                    None,
                )));
        for (i, pt) in job.before.ports.iter().enumerate() {
            loads_card = loads_card.child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .py(px(6.))
                    .when(i > 0, |this| this.border_t_1().border_color(p.divider))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(port_badge(
                                p,
                                i,
                                l.port_name(f, i),
                                pt.charging,
                                pt.connected,
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(if pt.connected { p.ink } else { p.ink_muted })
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
        }

        let panel = stack()
            .child(header_card)
            .child(steps_card)
            .child(loads_card);

        // Fixed footer pinned outside scroll container (tested at minimum 660x470 window size)
        let mut footer = div()
            .v_flex()
            .flex_shrink_0()
            .w_full()
            .px(px(22.))
            .py(px(12.))
            .gap(px(8.))
            .bg(p.surface)
            .border_t_1()
            .border_color(p.hairline)
            .child(hint(
                p,
                t(
                    "关口或分配 0 W 将中断供电。按序执行，每步重新校验；遇异常立即停止，已执行步骤保留。",
                    "Turning off or allocating 0 W interrupts power. Rechecked per step; stops on error without rollback.",
                ),
            ));

        if !valid {
            footer = footer.child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.danger)
                    .child(t(
                        "预览已失效，请取消并重新检查。",
                        "Preview expired. Review again.",
                    )),
            );
        }

        let footer = footer.child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(btn(
                    cx,
                    "cancel-scene",
                    t("取消", "Cancel"),
                    |this, _, _| this.editor.review = None,
                ))
                .child(
                    btn(
                        cx,
                        "apply-scene",
                        if index.is_some() {
                            t("允许本次会话自动执行", "Allow for this session")
                        } else {
                            t("确认执行一次", "Run once")
                        },
                        move |this, _, cx| {
                            let Some((job, idx)) = this.editor.review.take() else {
                                return;
                            };
                            this.desktop.update(cx, |d, cx| {
                                let en = d.is_english();
                                let m = &mut d.live;
                                if !m.online()
                                    || !job.before.valid(now())
                                    || m.epoch() != job.epoch
                                    || job.key != m.key
                                    || m.pending != 0
                                {
                                    return;
                                }
                                if let Some(i) = idx {
                                    if let Some(r) = m
                                        .profile()
                                        .and_then(|pr| pr.rules.get(i))
                                        .filter(|r| {
                                            r.enabled && r.scene.as_ref() == Some(&job.scene)
                                        })
                                        .cloned()
                                    {
                                        m.disarm();
                                        m.armed = Some((i, r));
                                        m.note = format!(
                                            "{} · {}",
                                            tr(en, "已授权自动执行", "Armed"),
                                            job.scene.name
                                        );
                                        m.submit(Request::Audit(m.key.clone(), m.note.clone()));
                                    }
                                } else {
                                    if m.remaining.as_ref() == Some(&job.scene) {
                                        m.remaining = None;
                                    }
                                    if m.suggestion.as_ref() == Some(&job.scene) {
                                        m.suggestion = None;
                                    }
                                    m.submit(Request::Scene(Box::new(job)));
                                }
                                cx.notify();
                            });
                        },
                    )
                    .primary()
                    .disabled(!valid || l.pending > 0),
                ),
        );

        (panel, footer)
    }

    pub(super) fn automations(
        &self,
        p: &Palette,
        f: &Facts,
        l: &Monitor,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let t = |z, e| tr(en, z, e);
        let e = &self.editor;
        let mut all = automation::presets(f, en, e.priority);
        let count = all.len();
        if let Some(prof) = l.profile() {
            all.extend(prof.scenes.clone());
        }
        if self.page == Page::Rules {
            return self.rules(p, &all, f, l, en, cx);
        }

        let mut content = stack();

        // Pending suggestions / unsent steps banners
        for (i, s) in [&l.remaining, &l.suggestion].into_iter().enumerate() {
            if let Some(scene) = s {
                let sc = scene.clone();
                let label = if i == 0 {
                    t("上次未下发的步骤", "Unsent steps")
                } else {
                    t("规则建议场景", "Suggested by rule")
                };
                content = content.child(
                    banner(
                        p,
                        if i == 0 { Tone::Warn } else { Tone::Info },
                        if i == 0 {
                            IconName::TriangleAlert
                        } else {
                            IconName::Sparkles
                        },
                        format!("{label} · {}", sc.name),
                        Some(sc.summary(f, en).into()),
                    )
                    .child(
                        row()
                            .child(
                                btn(
                                    cx,
                                    ("suggested", i),
                                    t("重新预览", "Review"),
                                    move |this, _, cx| this.preview(sc.clone(), None, cx),
                                )
                                .primary()
                                .disabled(!l.online() || l.pending > 0),
                            )
                            .child(btn(
                                cx,
                                ("dismiss", i),
                                t("忽略", "Dismiss"),
                                move |this, _, cx| {
                                    this.desktop.update(cx, |d, _| {
                                        if i == 0 {
                                            d.live.remaining = None
                                        } else {
                                            d.live.suggestion = None
                                        }
                                    })
                                },
                            )),
                    ),
                );
            }
        }

        // Laptop priority port bar
        let mut priority_btns = row();
        for (i, spec) in f
            .ports
            .iter()
            .enumerate()
            .filter(|(_, sp)| sp.name.starts_with('C'))
        {
            priority_btns = priority_btns.child(
                btn(cx, ("priority", i), spec.name.clone(), move |this, _, _| {
                    this.editor.priority = i
                })
                .selected(e.priority == i),
            );
        }

        let mut presets_card = card(p)
            .p(px(16.))
            .gap(px(12.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(section_header(
                        p,
                        IconName::Layers,
                        t("预设场景", "Built-in presets"),
                        Some(
                            t(
                                "点击预览核对负载后安全下发，或追加到下方自定义草稿。",
                                "Review live loads before running, or append steps into your custom draft.",
                            )
                            .into(),
                        ),
                    ))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(8.))
                            .child(hint(p, t("笔电优先端口", "Laptop port")))
                            .child(priority_btns),
                    ),
            );

        let mut custom_scenes_card = card(p).p(px(16.)).gap(px(10.)).child(section_header(
            p,
            IconName::Sparkles,
            t("我的场景", "My custom scenes"),
            None,
        ));
        let mut has_custom = false;

        for (i, s) in all.into_iter().enumerate() {
            let ok = s.validate(f, &l.tools).is_ok();
            let preview = s.clone();
            let mut buttons = row().child(
                btn(
                    cx,
                    ("preview", i),
                    t("预览", "Review"),
                    move |this, _, cx| this.preview(preview.clone(), None, cx),
                )
                .icon(IconName::Play)
                .disabled(!ok || !l.online() || l.pending != 0),
            );
            let draft = s.steps.clone();
            buttons = buttons.child(
                btn(
                    cx,
                    ("copy", i),
                    t("追加到草稿", "Append"),
                    move |this, _, _| this.editor.draft.extend(draft.clone()),
                )
                .icon(IconName::Plus)
                .disabled(!ok || e.draft.len() + s.steps.len() > 16),
            );
            if i >= count {
                buttons = buttons.child(
                    btn(
                        cx,
                        ("remove-scene", i),
                        t("移除", "Remove"),
                        move |this, _, cx| this.edit_profile(Edit::RemoveScene(i - count), cx),
                    )
                    .disabled(l.pending != 0),
                );
            }

            let scene_row = well(p)
                .v_flex()
                .p(px(12.))
                .gap(px(8.))
                .child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.ink)
                                .child(s.name.clone()),
                        )
                        .child(buttons),
                )
                .child(step_pipeline(p, &s.steps, f, en));

            if i < count {
                presets_card = presets_card.child(scene_row);
            } else {
                has_custom = true;
                custom_scenes_card = custom_scenes_card.child(scene_row);
            }
        }

        // Custom Scene Composer Card — promoted above presets whenever a draft is active
        let mut composer = card(p).p(px(14.)).gap(px(10.)).child(section_header(
            p,
            IconName::Pencil,
            t("自定义场景编排", "Compose custom scene"),
            Some(
                t(
                    "可从供电控制/状态屏的确认页加入步骤，或直接追加预设。已保存规则持有独立副本。",
                    "Add steps from Power/Display review or append presets. Saved rules keep their own copy.",
                )
                .into(),
            ),
        ));

        if !e.draft.is_empty() {
            let mut steps_well = well(p).v_flex().px(px(12.)).py(px(4.));
            for (i, step) in e.draft.iter().enumerate() {
                if step.request(f).is_ok() {
                    steps_well = steps_well.child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .py(px(6.))
                            .when(i > 0, |this| this.border_t_1().border_color(p.divider))
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(tag_pill(p, Tone::Brand, format!("{}", i + 1)))
                                    .child(
                                        div().text_sm().text_color(p.ink).child(step.label(f, en)),
                                    ),
                            )
                            .child(
                                row()
                                    .child(
                                        btn(cx, ("up", i), "↑", move |this, _, _| {
                                            this.editor.draft.swap(i, i - 1)
                                        })
                                        .disabled(i == 0),
                                    )
                                    .child(btn(
                                        cx,
                                        ("remove-step", i),
                                        t("移除", "Remove"),
                                        move |this, _, _| {
                                            this.editor.draft.remove(i);
                                        },
                                    )),
                            ),
                    );
                }
            }
            composer = composer.child(steps_well);
        }

        composer = composer.child(
            row()
                .child(
                    div().w(px(220.)).child(
                        Input::new(&e.name)
                            .id("scene-name")
                            .small()
                            .aria_label(t("场景名称", "Scene name")),
                    ),
                )
                .child(
                    btn(
                        cx,
                        "save-scene",
                        t("保存为新场景", "Save as new scene"),
                        |this, _, cx| {
                            let scene = Scene {
                                name: this.editor.name.read(cx).value().trim().to_owned(),
                                steps: this.editor.draft.clone(),
                            };
                            this.edit_profile(Edit::SaveScene(scene), cx);
                        },
                    )
                    .primary()
                    .disabled(e.draft.is_empty() || l.pending != 0),
                )
                .child(btn(
                    cx,
                    "clear-draft",
                    t("清空草稿", "Clear draft"),
                    |this, _, _| this.editor.draft.clear(),
                )),
        );

        if !e.draft.is_empty() {
            content = content.child(composer).child(presets_card);
            if has_custom {
                content = content.child(custom_scenes_card);
            }
            content
        } else {
            content = content.child(presets_card);
            if has_custom {
                content = content.child(custom_scenes_card);
            }
            content.child(composer)
        }
    }

    fn rules(
        &self,
        p: &Palette,
        all: &[Scene],
        f: &Facts,
        l: &Monitor,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let t = |z, e| tr(en, z, e);
        let e = &self.editor;

        let mut content = stack().child(banner(
            p,
            Tone::Info,
            IconName::ShieldCheck,
            t(
                "默认仅提醒或建议场景；每条规则冷却 30 分钟。",
                "Alerts & suggestions by default. 30 min cooldown per rule.",
            ),
            Some(
                t(
                    "规则仅在应用运行、当前设备在线且采样连续时触发。",
                    "Requires continuous readings on the currently active charger.",
                )
                .into(),
            ),
        ));

        // Existing rules card
        if let Some(prof) = l.profile()
            && !prof.rules.is_empty()
        {
            let mut rules_card = card(p).p(px(16.)).gap(px(10.)).child(section_header(
                p,
                IconName::Clock,
                t("已配置的规则", "Configured rules"),
                None,
            ));

            for (i, r) in prof.rules.iter().enumerate() {
                let armed = l.armed.as_ref().is_some_and(|(n, _)| *n == i);
                let (mode_label, mode_tone, dot) = if !r.enabled {
                    (t("已暂停", "Paused"), Tone::Neutral, false)
                } else if armed {
                    (t("自动执行中", "Armed"), Tone::Warn, true)
                } else if r.scene.is_some() {
                    (t("建议场景", "Suggest"), Tone::Info, false)
                } else {
                    (t("仅提醒", "Notify"), Tone::Ok, false)
                };

                let mut actions = row();
                if let Some(s) = &r.scene {
                    let scene = s.clone();
                    if !armed && r.enabled {
                        actions = actions.child(
                            btn(
                                cx,
                                ("arm", i),
                                t("授权自动执行…", "Authorize…"),
                                move |this, _, cx| this.preview(scene.clone(), Some(i), cx),
                            )
                            .icon(IconName::ShieldAlert)
                            .disabled(
                                !l.online() || l.pending != 0 || s.validate(f, &l.tools).is_err(),
                            ),
                        );
                    }
                }
                let mut toggle = r.clone();
                toggle.enabled = !r.enabled;
                let edit = r.clone();
                actions = actions
                    .child(
                        btn(
                            cx,
                            ("toggle-rule", i),
                            if r.enabled {
                                t("暂停", "Pause")
                            } else {
                                t("开启", "Enable")
                            },
                            move |this, _, cx| {
                                this.edit_profile(Edit::SaveRule(Some(i), toggle.clone()), cx)
                            },
                        )
                        .disabled(l.pending > 0),
                    )
                    .child(
                        btn(
                            cx,
                            ("edit-rule", i),
                            t("编辑", "Edit"),
                            move |this, win, cx| this.editor.load_rule(i, &edit, win, cx),
                        )
                        .disabled(l.pending > 0),
                    )
                    .child(
                        btn(
                            cx,
                            ("remove-rule", i),
                            t("移除", "Remove"),
                            move |this, _, cx| {
                                this.editor.editing = None;
                                this.edit_profile(Edit::RemoveRule(i), cx)
                            },
                        )
                        .disabled(l.pending > 0),
                    );

                let mut rule_tile = well(p).v_flex().p(px(12.)).gap(px(8.)).child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if r.enabled { p.ink } else { p.ink_muted })
                                .child(r.trigger.label(f, en)),
                        )
                        .child(status_pill(p, mode_tone, mode_label, dot)),
                );

                if let Some(s) = &r.scene {
                    rule_tile = rule_tile.child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(tag_pill(p, Tone::Brand, s.name.clone()))
                            .child(step_pipeline(p, &s.steps, f, en)),
                    );
                }

                rule_tile = rule_tile.child(actions);
                rules_card = rules_card.child(rule_tile);
            }
            content = content.child(rules_card);
        }

        // Structured Rule Builder Card
        let mut kind = row();
        for (i, name) in [
            t("每天定时", "Daily"),
            t("设备接入", "Connected"),
            t("持续低功率", "Low draw"),
            t("协议变化", "Protocol change"),
        ]
        .into_iter()
        .enumerate()
        {
            kind = kind.child(
                btn(cx, ("trigger", i), name, move |this, _, _| {
                    this.editor.trigger = i
                })
                .selected(e.trigger == i),
            );
        }

        let trigger_param = if e.trigger == 0 {
            row()
                .child(hint(p, t("本地时间 HH:MM", "Local time HH:MM")))
                .child(
                    div()
                        .w(px(110.))
                        .child(Input::new(&e.time).small().id("rule-time")),
                )
        } else {
            let mut ports = row().child(hint(p, t("监听端口", "Target port")));
            for spec in &f.ports {
                let n = spec.index;
                ports = ports.child(
                    btn(
                        cx,
                        ("rule-port", n),
                        spec.name.clone(),
                        move |this, _, _| this.editor.port = n,
                    )
                    .selected(e.port == n),
                );
            }
            ports
        };

        let mut action_picks = row().child(
            btn(
                cx,
                "alert-only",
                t("仅提醒", "Alert only"),
                |this, _, _| this.editor.selected = None,
            )
            .selected(e.selected.is_none()),
        );
        for (i, s) in all.iter().enumerate() {
            let scene = s.clone();
            action_picks = action_picks.child(
                btn(cx, ("rule-scene", i), s.name.clone(), move |this, _, _| {
                    this.editor.selected = Some(scene.clone())
                })
                .selected(e.selected.as_ref() == Some(s))
                .disabled(s.validate(f, &l.tools).is_err()),
            );
        }

        let mut builder = card(p)
            .p(px(16.))
            .gap(px(12.))
            .child(section_header(
                p,
                if e.editing.is_some() {
                    IconName::Pencil
                } else {
                    IconName::Plus
                },
                if e.editing.is_some() {
                    t("编辑规则", "Edit rule")
                } else {
                    t("新建自动化规则", "New automation rule")
                },
                None,
            ))
            .child(
                well(p)
                    .v_flex()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(heading(p, t("1. 触发条件", "1. When triggered")))
                    .child(kind)
                    .child(trigger_param),
            )
            .child(
                well(p)
                    .v_flex()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(heading(p, t("2. 执行动作", "2. Then")))
                    .child(action_picks)
                    .when_some(e.selected.as_ref(), |this, s| {
                        this.child(step_pipeline(p, &s.steps, f, en))
                    }),
            );

        builder = builder.child(
            row()
                .child(
                    btn(
                        cx,
                        "save-rule",
                        t("保存并开启提醒", "Save & enable alerts"),
                        |this, _, cx| {
                            let e = &this.editor;
                            let trigger = match e.trigger {
                                0 => match Trigger::time(e.time.read(cx).value().as_ref()) {
                                    Ok(t) => t,
                                    Err(err) => {
                                        this.note(cx, &err.to_string());
                                        return;
                                    }
                                },
                                1 => Trigger::Connected(e.port),
                                2 => Trigger::Low(e.port),
                                _ => Trigger::Protocol(e.port),
                            };
                            let r = Rule {
                                trigger,
                                scene: e.selected.clone(),
                                enabled: true,
                            };
                            let i = this.editor.editing.take();
                            this.edit_profile(Edit::SaveRule(i, r), cx);
                        },
                    )
                    .primary()
                    .disabled(l.pending > 0 || !l.online()),
                )
                .when(e.editing.is_some(), |r| {
                    r.child(btn(
                        cx,
                        "cancel-edit",
                        t("取消编辑", "Cancel edit"),
                        |this, _, _| this.editor.editing = None,
                    ))
                }),
        );

        content.child(builder)
    }
}
