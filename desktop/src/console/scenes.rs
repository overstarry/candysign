use super::*;
use crate::{
    automation::{self, Edit, Profile, Rule, Scene, Trigger},
    service::Run,
};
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
                .position(|p| p.name.starts_with('C'))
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

impl Console {
    fn edit_profile(&self, edit: Edit, cx: &mut Context<Self>) {
        let l = &self.desktop.read(cx).live;
        if l.pending == 0 {
            let key = l.key.clone();
            self.desktop.update(cx, |d, _| d.live.disarm());
            self.send(cx, Request::Edit(key, edit));
        }
    }
    pub(super) fn devices(&self, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        let t = |z, e| tr(en, z, e);
        let mut content = stack().child(heading(t("已保存的充电器", "Saved chargers")));
        if l.book.devices.is_empty() {
            return content.child(hint(
                cx,
                t(
                    "验证地址后添加第一台设备。",
                    "Verify a connection to add your first device.",
                ),
            ));
        }
        let mut devices = row();
        for (i, (key, p)) in l.book.devices.iter().enumerate() {
            let active = *key == l.key;
            let key = key.clone();
            devices = devices.child(
                btn(
                    cx,
                    ("switch-device", i),
                    p.name.clone(),
                    move |this, _, cx| {
                        this.desktop.update(cx, |d, _| d.live.invalidate());
                        this.send(cx, Request::Switch(key.clone()));
                    },
                )
                .selected(active)
                .disabled(l.pending > 0 || (active && l.online())),
            );
        }
        content=content.child(devices).child(hint(cx,t("仅当前设备采集和运行规则。切换前先验证新连接，切换时撤销自动执行授权。","Only the active charger is monitored. Switching verifies the target and revokes automation.")));
        if let Some(f) = &l.facts
            && l.profile().is_some()
        {
            let mut names = row().child(
                div()
                    .w(px(200.))
                    .child(Input::new(&self.editor.device).small().id("device-name")),
            );
            for (i, p) in f.ports.iter().enumerate() {
                names = names.child(
                    div()
                        .w(px(88.))
                        .child(p.name.clone())
                        .child(Input::new(&self.editor.aliases[i]).small().id(("alias", i))),
                );
            }
            content = content
                .child(heading(t("设备名称与端口别名", "Charger and port aliases")))
                .child(names)
                .child(
                    row().child(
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
                    ),
                );
        }
        content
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
    fn review_scene(
        &self,
        job: &Run,
        index: Option<usize>,
        f: &Facts,
        l: &Monitor,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let t = |z, e| tr(en, z, e);
        let valid = job.key == l.key
            && job.epoch == l.epoch()
            && job.before.valid(now())
            && l.online()
            && job.scene.validate(f, &l.tools).is_ok();
        let mut panel = stack().child(heading(format!(
            "{} · {}",
            if index.is_some() {
                t("授权自动执行", "Authorize automation")
            } else {
                t("预览场景", "Review scene")
            },
            job.scene.name
        )));
        if let Some(rule) = index.and_then(|i| l.profile()?.rules.get(i)) {
            panel=panel.child(heading(rule.trigger.label(f,en))).child(hint(cx,t("触发时将无需再次确认。仅本次会话的这一条规则可自动执行，休眠、断线、改配置或切换设备后失效。","Runs without another prompt. Only this rule for this session. Sleep, disconnect, edits or device changes revoke access.")));
        }
        for (i, action) in job.scene.steps.iter().enumerate() {
            if action.request(f).is_err() {
                continue;
            }
            panel = panel.child(line(
                cx,
                format!("{}. {}", i + 1, action.label(f, en)),
                if action.readable() {
                    t("核对读回", "Read back")
                } else {
                    t("仅确认受理", "Acceptance only")
                },
            ));
        }
        panel = panel.child(heading(t("当前负载", "Current loads")));
        for (i, p) in job.before.ports.iter().enumerate() {
            panel = panel.child(line(
                cx,
                format!("{} · {}", l.port_name(f, i), p.name(en)),
                format!("{} W", device::power(p.watts())),
            ));
        }
        panel=panel.child(hint(cx,t("关口或分配 0 W 将中断供电。按序执行，每步重新校验。遇到异常立即停止，已执行的步骤保留。","Turning off or allocating 0 W interrupts power. Each step is rechecked. Stops on failure without rollback.")));
        if !valid {
            panel = panel.child(heading(t("预览失效，请重新检查", "Expired. Review again.")));
        }
        panel.child(
            row()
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
                                        .and_then(|p| p.rules.get(i))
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
        )
    }

    pub(super) fn automations(&self, f: &Facts, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        if let Some((job, idx)) = &self.editor.review {
            return self.review_scene(job, *idx, f, l, en, cx);
        }
        let t = |z, e| tr(en, z, e);
        let e = &self.editor;
        let mut all = automation::presets(f, en, e.priority);
        let count = all.len();
        if let Some(p) = l.profile() {
            all.extend(p.scenes.clone());
        }
        if self.page == Page::Rules {
            return self.rules(&all, f, l, en, cx);
        }
        let mut content = stack();
        for (i, s) in [&l.remaining, &l.suggestion].into_iter().enumerate() {
            if let Some(scene) = s {
                let s = scene.clone();
                let label = if i == 0 {
                    t("上次未下发的步骤", "Unsent steps")
                } else {
                    t("规则建议", "Suggested by rule")
                };
                content = content
                    .child(heading(format!("{} · {}", label, s.name)))
                    .child(hint(cx, s.summary(f, en)))
                    .child(
                        row()
                            .child(
                                btn(
                                    cx,
                                    ("suggested", i),
                                    t("重新预览", "Review"),
                                    move |this, _, cx| this.preview(s.clone(), None, cx),
                                )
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
                    );
            }
        }
        let mut priority = row().child(hint(cx, t("笔电优先端口", "Laptop port")));
        for (i, p) in f
            .ports
            .iter()
            .enumerate()
            .filter(|(_, p)| p.name.starts_with('C'))
        {
            priority = priority.child(
                btn(cx, ("priority", i), p.name.clone(), move |this, _, _| {
                    this.editor.priority = i
                })
                .selected(e.priority == i),
            );
        }
        content = content.child(priority);
        for (i, s) in all.into_iter().enumerate() {
            if i == count {
                content = content.child(heading(t("我的场景", "My scenes")));
            }
            let ok = s.validate(f, &l.tools).is_ok();
            let preview = s.clone();
            let mut buttons = row().child(
                btn(
                    cx,
                    ("preview", i),
                    t("预览", "Review"),
                    move |this, _, cx| this.preview(preview.clone(), None, cx),
                )
                .disabled(!ok || !l.online() || l.pending != 0),
            );
            let draft = s.steps.clone();
            buttons = buttons.child(
                btn(
                    cx,
                    ("copy", i),
                    t("追加到草稿", "Append to draft"),
                    move |this, _, _| this.editor.draft.extend(draft.clone()),
                )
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
            content = content.child(
                div()
                    .v_flex()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .pb_2()
                    .gap_1()
                    .child(
                        row()
                            .justify_between()
                            .child(div().font_weight(FontWeight::MEDIUM).child(s.name.clone()))
                            .child(buttons),
                    )
                    .child(hint(cx, s.summary(f, en))),
            );
        }
        content=content.child(heading(t("自定义场景","Custom scene"))).child(hint(cx,t("从供电控制或状态屏的确认页添加步骤，也可追加预设。已保存的规则保留自己的动作副本。","Add steps from Power or Display review, or append a preset. Saved rules keep a copy.")));
        for (i, step) in e.draft.iter().enumerate() {
            if step.request(f).is_ok() {
                content = content.child(
                    row()
                        .child(format!("{}. {}", i + 1, step.label(f, en)))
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
                );
            }
        }
        content.child(
            row()
                .child(
                    div().w(px(210.)).child(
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
                    .disabled(e.draft.is_empty() || l.pending != 0),
                )
                .child(btn(
                    cx,
                    "clear-draft",
                    t("清空草稿", "Clear draft"),
                    |this, _, _| this.editor.draft.clear(),
                )),
        )
    }

    fn rules(&self, all: &[Scene], f: &Facts, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        let t = |z, e| tr(en, z, e);
        let e = &self.editor;
        let mut content=stack().child(hint(cx,t("默认仅提醒或建议场景。规则仅在应用运行、当前设备在线且采样连续时触发。每条规则冷却 30 分钟。","Alerts and suggestions by default. Requires continuous readings on the active charger. Cooldown 30 min.")));
        if let Some(p) = l.profile() {
            for (i, r) in p.rules.iter().enumerate() {
                let armed = l.armed.as_ref().is_some_and(|(n, _)| *n == i);
                let mode = if !r.enabled {
                    t("已暂停", "Paused")
                } else if armed {
                    t("自动执行", "Armed")
                } else if r.scene.is_some() {
                    t("建议", "Suggest")
                } else {
                    t("仅提醒", "Notify")
                };
                content = content.child(line(cx, r.trigger.label(f, en), mode));
                let mut actions = row();
                if let Some(s) = &r.scene {
                    content = content.child(hint(cx, format!("{} · {}", s.name, s.summary(f, en))));
                    let scene = s.clone();
                    if !armed && r.enabled {
                        actions = actions.child(
                            btn(
                                cx,
                                ("arm", i),
                                t("授权自动执行…", "Authorize…"),
                                move |this, _, cx| this.preview(scene.clone(), Some(i), cx),
                            )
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
                content = content.child(actions);
            }
        }
        content = content.child(heading(if e.editing.is_some() {
            t("编辑规则", "Edit rule")
        } else {
            t("新建规则", "New rule")
        }));
        let mut kind = row();
        for (i, name) in [
            t("每天", "Daily"),
            t("接入", "Connected"),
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
        content = content.child(kind);
        if e.trigger == 0 {
            content = content.child(
                row()
                    .child(hint(cx, t("本地时间 HH:MM", "Local time HH:MM")))
                    .child(
                        div()
                            .w(px(104.))
                            .child(Input::new(&e.time).small().id("rule-time")),
                    ),
            );
        } else {
            let mut ports = row();
            for p in &f.ports {
                let n = p.index;
                ports = ports.child(
                    btn(cx, ("rule-port", n), p.name.clone(), move |this, _, _| {
                        this.editor.port = n
                    })
                    .selected(e.port == n),
                );
            }
            content = content.child(ports);
        }
        let mut actions = row().child(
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
            actions = actions.child(
                btn(cx, ("rule-scene", i), s.name.clone(), move |this, _, _| {
                    this.editor.selected = Some(scene.clone())
                })
                .selected(e.selected.as_ref() == Some(s))
                .disabled(s.validate(f, &l.tools).is_err()),
            );
        }
        content = content
            .child(heading(t("触发后", "When triggered")))
            .child(actions);
        if let Some(s) = &e.selected {
            content = content.child(hint(cx, s.summary(f, en)));
        }
        content.child(
            row()
                .child(
                    btn(
                        cx,
                        "save-rule",
                        t("保存并开启提醒", "Save and enable alerts"),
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
        )
    }
}
