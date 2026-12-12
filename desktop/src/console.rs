use crate::{
    Desktop,
    device::{self, Action as Control, Facts, Sample, tr},
    diagnostics,
    history::Point as ReadingPoint,
    mcp::now,
    monitor::Monitor,
    service::{Approval, Request},
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    assets::IconName,
    component::{Icon, progress::Progress},
};
use gpui_kit::{
    component::{
        ActiveTheme, ColorName, Disableable, Selectable, Sizable, StyledExt, Theme, ThemeMode,
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        scroll::ScrollableElement,
    },
    *,
};
use std::collections::BTreeSet;

mod analysis;
mod controls;
mod extensions;
mod scenes;

pub fn stamp(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

pub fn plot(
    lines: Vec<(Vec<ReadingPoint>, Hsla)>,
    from: i64,
    until: i64,
    height: f32,
) -> impl IntoElement {
    let top = lines
        .iter()
        .flat_map(|(points, _)| points.iter().map(|x| x.watts))
        .fold(0.01, f64::max);
    div()
        .v_flex()
        .w_full()
        .gap_1()
        .child(
            div()
                .text_xs()
                .child(format!("0 – {} W", device::power(top))),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    for (line, color) in lines {
                        let mut path = PathBuilder::stroke(px(1.8));
                        let mut segment = None;
                        for p in &line {
                            let x =
                                ((p.at - from) as f32 / (until - from).max(1) as f32).clamp(0., 1.);
                            let pos = point(
                                bounds.left() + bounds.size.width * x,
                                bounds.bottom()
                                    - px(1.)
                                    - (bounds.size.height - px(2.)) * (p.watts / top) as f32,
                            );
                            if segment != Some(p.segment) {
                                path.move_to(pos);
                                path.line_to(point(pos.x + px(0.8), pos.y));
                                segment = Some(p.segment);
                            } else {
                                path.line_to(pos)
                            }
                        }
                        if let Ok(p) = path.build() {
                            window.paint_path(p, color)
                        }
                    }
                },
            )
            .w_full()
            .h(px(height)),
        )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Power,
    History,
    Diagnosis,
    Display,
    Events,
    Scenes,
    Rules,
    Extensions,
    Settings,
}
const PAGES: [(Page, &str, &str); 10] = [
    (Page::Overview, "端口总览", "Overview"),
    (Page::Power, "供电控制", "Power"),
    (Page::History, "记录与对比", "History"),
    (Page::Diagnosis, "充电诊断", "Diagnostics"),
    (Page::Display, "状态屏", "Display"),
    (Page::Events, "事件与通知", "Events"),
    (Page::Scenes, "场景", "Scenes"),
    (Page::Rules, "自动化规则", "Rules"),
    (Page::Extensions, "扩展与组件", "Extensions"),
    (Page::Settings, "连接与偏好", "Settings"),
];

pub struct Console {
    desktop: Entity<Desktop>,
    page: Page,
    endpoint: Entity<InputState>,
    price: Entity<InputState>,
    editor: scenes::Editor,
    extensions: extensions::Fields,
    device_key: String,
    selected: BTreeSet<usize>,
    allocations: Vec<controls::AllocationField>,
    approval: Option<Approval>,
    period: i64,
    offset: i64,
    _observer: Subscription,
}

fn btn(
    cx: &Context<Console>,
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cb: impl Fn(&mut Console, &mut Window, &mut Context<Console>) + 'static,
) -> Button {
    Button::new(id)
        .small()
        .label(label)
        .on_click(cx.listener(move |this, _, win, cx| {
            cb(this, win, cx);
            cx.notify()
        }))
}
fn heading(label: impl Into<SharedString>) -> Div {
    div()
        .pt_2()
        .font_weight(FontWeight::SEMIBOLD)
        .child(label.into())
}
fn hint(cx: &Context<Console>, label: impl Into<SharedString>) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label.into())
}
fn line(
    cx: &Context<Console>,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
) -> Div {
    div()
        .h_flex()
        .flex_wrap()
        .gap_2()
        .justify_between()
        .border_b_1()
        .border_color(cx.theme().border)
        .py_2()
        .child(label.into())
        .child(div().font_weight(FontWeight::MEDIUM).child(value.into()))
}
fn row() -> Div {
    div().h_flex().gap_2().flex_wrap()
}
fn stack() -> Div {
    div().v_flex().gap_3().w_full()
}
fn color(index: usize, cx: &Context<Console>) -> Hsla {
    let palette = [
        ColorName::Blue,
        ColorName::Orange,
        ColorName::Emerald,
        ColorName::Violet,
        ColorName::Pink,
    ];
    palette[index % palette.len()].scale(if cx.theme().is_dark() { 400 } else { 600 })
}

impl Desktop {
    pub fn connection_status(&self) -> &'static str {
        if self.live.asleep {
            return self.text("已休眠", "Suspended");
        }
        if !self.live.failure.is_empty() {
            return self.text("离线", "Offline");
        }
        if self.live.online() {
            return self.text("在线", "Online");
        }
        if self.live.pending > 0 {
            return self.text("正在连接", "Connecting");
        }
        if !self.live.configured {
            return self.text("待配置", "Set up");
        }
        self.text("数据过期", "Stale")
    }
}

impl Console {
    pub fn new(desktop: Entity<Desktop>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let d = desktop.read(cx);
        let mut last_request = d.scene_request;
        let page = if last_request.is_some() {
            Page::Scenes
        } else if d.live.configured {
            Page::Overview
        } else {
            Page::Settings
        };
        let fee = d.live.prefs.price.to_string();
        let endpoint = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("HTTPS MCP URL")
        });
        let price = cx.new(|cx| InputState::new(window, cx).default_value(fee));
        let observer = cx.observe(&desktop, move |this, d, cx| {
            let request = d.read(cx).scene_request;
            if request.is_some() && request != last_request {
                this.navigate(Page::Scenes, cx);
            }
            last_request = request;
            cx.notify();
        });
        Self {
            editor: scenes::Editor::new(window, cx),
            extensions: extensions::Fields::new(window, cx),
            desktop,
            page,
            endpoint,
            price,
            device_key: String::new(),
            selected: BTreeSet::new(),
            allocations: vec![],
            approval: None,
            period: 3600,
            offset: 0,
            _observer: observer,
        }
    }
    fn send(&self, cx: &mut Context<Self>, r: Request) {
        self.desktop.update(cx, |d, cx| {
            d.live.note.clear();
            d.live.submit(r);
            cx.notify()
        })
    }
    fn note(&self, cx: &mut Context<Self>, s: &str) {
        self.desktop.update(cx, |d, cx| {
            d.live.note = s.to_owned();
            cx.notify()
        });
    }
    fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.editor.review = None;
        self.approval = None;
        if self.desktop.read(cx).live.facts.is_some()
            && matches!(page, Page::History | Page::Events)
        {
            self.load_period(cx);
        }
        if page == Page::Diagnosis && self.desktop.read(cx).live.configured {
            self.desktop.update(cx, |d, cx| d.refresh(cx));
        }
    }
    fn load_period(&self, cx: &mut Context<Self>) {
        let end = now() + 1 - self.period * self.offset;
        self.send(cx, Request::Report(end - self.period, end));
    }
    fn prefs(&self, cx: &mut Context<Self>, f: impl FnOnce(&mut Desktop)) {
        self.desktop.update(cx, |d, cx| {
            f(d);
            d.save_prefs();
            d.notify_status(cx);
        });
    }

    fn settings(&self, d: &Desktop, cx: &Context<Self>) -> Div {
        let t = |z, e| d.text(z, e);
        let l = &d.live;
        let mut language = row();
        let mut appearance = row();
        for (i, (label, value)) in [
            (t("跟随系统", "System"), None),
            ("简体中文", Some(false)),
            ("English", Some(true)),
        ]
        .into_iter()
        .enumerate()
        {
            language = language.child(
                btn(cx, ("language", i), label, move |this, win, cx| {
                    this.prefs(cx, |d| d.language = value);
                    win.set_window_title(this.desktop.read(cx).settings_title());
                })
                .selected(d.language == value),
            );
        }
        for (i, (label, value)) in [
            (t("跟随系统", "System"), None),
            (t("浅色", "Light"), Some(ThemeMode::Light)),
            (t("深色", "Dark"), Some(ThemeMode::Dark)),
        ]
        .into_iter()
        .enumerate()
        {
            appearance = appearance.child(
                btn(cx, ("appearance", i), label, move |this, win, cx| {
                    this.prefs(cx, |d| d.appearance = value);
                    if let Some(mode) = value {
                        Theme::change(mode, Some(win), cx)
                    } else {
                        Theme::sync_system_appearance(Some(win), cx)
                    }
                })
                .selected(d.appearance == value),
            );
        }
        let mut tray = row().child(
            btn(cx, "all", t("总功率", "Total"), |this, _, cx| {
                this.prefs(cx, |d| d.live.prefs.tray_port = None)
            })
            .selected(l.prefs.tray_port.is_none()),
        );
        if let Some(f) = &l.facts {
            for (i, p) in f.ports.iter().enumerate() {
                tray = tray.child(
                    btn(cx, ("tray", i), p.name.clone(), move |this, _, cx| {
                        this.prefs(cx, |d| d.live.prefs.tray_port = Some(i))
                    })
                    .selected(l.prefs.tray_port == Some(i)),
                );
            }
        }
        let connect = btn(
            cx,
            "connect",
            t("验证并保存", "Verify & save"),
            |this, win, cx| {
                let raw = zeroize::Zeroizing::new(this.endpoint.read(cx).value().to_string());
                this.endpoint = cx.new(|cx| {
                    InputState::new(win, cx)
                        .masked(true)
                        .placeholder("HTTPS MCP URL")
                });
                this.desktop.update(cx, |d, _| d.live.invalidate());
                this.send(cx, Request::Connect(raw));
            },
        )
        .primary()
        .disabled(l.pending > 0);
        let save_price = btn(cx, "save-price", t("保存", "Save"), |this, _, cx| {
            let value = this.price.read(cx).value().trim().parse::<f64>();
            if let Ok(n) = value
                && n.is_finite()
                && n >= 0.
            {
                this.prefs(cx, |d| d.live.prefs.price = n);
                this.note(cx, "已保存 · Saved");
            } else {
                this.note(cx, "请输入非负电价 / Invalid price")
            }
        });
        let description = t(
            "输入设备的 HTTPS 地址。验证成功后保存到系统凭据库，历史数据仅保留在本机。",
            "Enter an HTTPS endpoint. Verified credentials go to the OS vault. History stays local.",
        );
        let address = Input::new(&self.endpoint)
            .id("endpoint")
            .aria_label("HTTPS MCP URL");
        stack()
            .child(self.devices(l, d.is_english(), cx))
            .child(heading(t("MCP 设备连接", "MCP connection")))
            .child(hint(cx, description))
            .child(
                row()
                    .child(div().flex_1().min_w(px(210.)).child(address))
                    .child(connect),
            )
            .child(line(
                cx,
                t("可用工具", "Available tools"),
                l.tools.len().to_string(),
            ))
            .child(heading(t("菜单栏读数", "Tray reading")))
            .child(tray)
            .child(heading(t("语言", "Language")))
            .child(language)
            .child(heading(t("外观", "Appearance")))
            .child(appearance)
            .child(heading(t(
                "电价 · 每 kWh（0 关闭估算）",
                "Price per kWh · 0 disables estimate",
            )))
            .child(
                row()
                    .child(div().w(px(130.)).child(Input::new(&self.price)))
                    .child(save_price),
            )
    }

    fn overview(&self, f: &Facts, l: &Monitor, s: &Sample, en: bool, cx: &Context<Self>) -> Div {
        let n = s.ports.iter().filter(|p| p.charging).count();
        let fraction = (100. * s.total() / f64::from(f.max_power_budget)).min(100.);
        let mut content = stack()
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .items_baseline()
                            .child(
                                div()
                                    .text_3xl()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(device::power(s.total())),
                            )
                            .child(hint(cx, format!("/ {} W", f.max_power_budget))),
                    )
                    .child(hint(
                        cx,
                        format!(
                            "{n} / {} {} · {}",
                            f.ports.len(),
                            tr(en, "充电中", "charging"),
                            stamp(s.time)
                        ),
                    )),
            )
            .child(
                Progress::new("budget")
                    .value(fraction as f32)
                    .color(color(1, cx))
                    .xsmall(),
            );
        for (i, (spec, p)) in f.ports.iter().zip(&s.ports).enumerate() {
            let mut labels = div().v_flex().gap_1().child(
                div().font_weight(FontWeight::MEDIUM).child(
                    l.profile()
                        .and_then(|v| v.aliases.get(i))
                        .filter(|s| !s.is_empty())
                        .map_or_else(
                            || p.name(en).to_owned(),
                            |s| format!("{s} · {}", p.name(en)),
                        ),
                ),
            );
            let mut details = vec![p.status(en).to_owned()];
            if p.connected {
                details.push(format!(
                    "{:.3} V × {:.3} A",
                    p.vout_mv / 1000.,
                    p.iout_ma / 1000.
                ));
                if let Some(protocol) = &p.fc_protocol {
                    details.push(protocol.clone())
                }
                if let Some(temp) = &p.die_temperature {
                    details.push(temp.clone())
                }
                if let Some(mwh) = p.session_charge_mwh {
                    details.push(format!("{mwh} mWh"))
                }
            }
            labels = labels.child(hint(cx, details.join(" · ")));
            let power = div()
                .v_flex()
                .items_end()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{} W", device::power(p.watts()))),
                )
                .child(hint(
                    cx,
                    format!("{} {} W", tr(en, "上限", "Max"), spec.power),
                ));
            content = content.child(
                div()
                    .h_flex()
                    .gap_3()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .w(px(35.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(spec.name.clone()),
                    )
                    .child(labels.flex_1().min_w_0())
                    .when(p.connected && l.recent[i].len() > 1, |v| {
                        let data = &l.recent[i];
                        v.child(div().w(px(112.)).child(plot(
                            vec![(data.clone(), color(i, cx))],
                            data[0].at,
                            s.time,
                            26.,
                        )))
                    })
                    .child(power),
            );
        }
        content.child(
            row()
                .child(btn(
                    cx,
                    "history",
                    tr(en, "查看历史", "History"),
                    |this, _, cx| this.navigate(Page::History, cx),
                ))
                .child(btn(
                    cx,
                    "power",
                    tr(en, "调整供电", "Power controls"),
                    |this, _, cx| this.navigate(Page::Power, cx),
                )),
        )
    }
}

impl Render for Console {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let data = &self.desktop.read(cx).live;
        if self.device_key != data.key
            || data
                .facts
                .as_ref()
                .is_some_and(|f| f.ports.len() != self.allocations.len())
        {
            self.device_key = data.key.clone();
            let profile = data.profile().cloned().unwrap_or_default();
            let facts = data.facts.clone();
            self.editor = scenes::Editor::new(window, cx);
            self.editor
                .load_profile(profile, facts.as_ref(), window, cx);
            self.approval = None;
            self.selected.clear();
            if let Some(f) = facts {
                let initial = f.max_power_budget / f.ports.len() as u32;
                self.allocations = f
                    .ports
                    .iter()
                    .map(|p| {
                        controls::AllocationField::new(p.power, initial.min(p.power), window, cx)
                    })
                    .collect();
            }
        }
        let d = self.desktop.read(cx);
        let en = d.is_english();
        let l = &d.live;
        let mut nav = div()
            .v_flex()
            .w(px(156.))
            .h_full()
            .id("sidebar")
            .overflow_y_scrollbar()
            .border_r_1()
            .border_color(cx.theme().border)
            .p_3()
            .gap_2()
            .flex_shrink_0()
            .bg(cx.theme().muted)
            .child(
                row()
                    .pt_2()
                    .pb_3()
                    .child(Icon::new(IconName::Zap).text_color(color(1, cx)).size_5())
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("CandySign")),
            );
        let mut title = "";
        for (i, (page, zh, eng)) in PAGES.into_iter().enumerate() {
            if self.page == page {
                title = tr(en, zh, eng)
            }
            let icon = match page {
                Page::Overview => IconName::LayoutDashboard,
                Page::Power => IconName::SlidersHorizontal,
                Page::Display => IconName::Monitor,
                Page::Diagnosis => IconName::Activity,
                Page::Events => IconName::Bell,
                Page::History => IconName::ChartLine,
                Page::Settings => IconName::Settings,
                Page::Scenes => IconName::Layers,
                Page::Rules => IconName::Clock,
                Page::Extensions => IconName::Plug,
            };
            nav = nav.child(
                btn(cx, ("nav", i), tr(en, zh, eng), move |this, _, cx| {
                    this.navigate(page, cx)
                })
                .ghost()
                .h(px(30.))
                .icon(icon)
                .justify_start()
                .selected(self.page == page)
                .w_full(),
            );
        }
        nav = nav.child(div().flex_1()).child(
            div()
                .border_t_1()
                .border_color(cx.theme().border)
                .pt_3()
                .child(
                    l.facts
                        .as_ref()
                        .map(|f| {
                            l.profile()
                                .map_or_else(|| f.product_family.clone(), |p| p.name.clone())
                        })
                        .unwrap_or_else(|| "MCP".into()),
                )
                .child(hint(cx, d.connection_status())),
        );
        let mut shell = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_4()
            .gap_3()
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        btn(
                            cx,
                            "refresh",
                            if l.pending > 0 {
                                tr(en, "处理中…", "Working…")
                            } else {
                                tr(en, "刷新", "Refresh")
                            },
                            |this, _, cx| {
                                this.desktop.update(cx, |d, cx| d.refresh(cx));
                            },
                        )
                        .disabled(l.pending > 0 || !l.configured),
                    ),
            );
        if let Some((_, rule)) = &l.armed {
            let label = rule
                .scene
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_default();
            shell = shell.child(
                row()
                    .child(format!(
                        "{} · {}",
                        tr(en, "自动执行中", "Automation armed"),
                        label
                    ))
                    .child(btn(
                        cx,
                        "revoke",
                        tr(en, "立即撤销", "Revoke now"),
                        |this, _, cx| {
                            this.desktop.update(cx, |d, cx| {
                                let note =
                                    tr(d.is_english(), "已撤销自动执行", "Automation revoked")
                                        .to_owned();
                                d.live.disarm();
                                d.live.note = note.clone();
                                d.live.submit(Request::Audit(d.live.key.clone(), note));
                                cx.notify();
                            })
                        },
                    )),
            );
        }
        if !l.failure.is_empty() {
            shell = shell.child(hint(
                cx,
                format!(
                    "{} · {}",
                    tr(en, "上次读取失败", "Last read failed"),
                    l.failure
                ),
            ))
        }
        if !l.note.is_empty() {
            shell = shell.child(div().text_xs().child(l.note.clone()))
        }
        if !l.online() && l.snapshot.is_some() {
            shell = shell.child(heading(tr(
                en,
                "上次读数 · 非实时",
                "Last reading · Not live",
            )))
        }
        let mut review_footer = None;
        let content = match (self.page, &l.facts, &l.snapshot) {
            (Page::Settings, _, _) => self.settings(d, cx),
            (Page::Extensions, _, _) => self.extensions(l, en, cx),
            (Page::Scenes | Page::Rules, Some(f), _) => {
                if let Some((job, index)) = &self.editor.review {
                    let (details, footer) = self.review_scene(job, *index, f, l, en, cx);
                    review_footer = Some(footer);
                    details
                } else {
                    self.automations(f, l, en, cx)
                }
            }
            (Page::Events, _, _) => self.events(l, en, cx),
            (Page::History, Some(f), _) => self.history(f, l, en, cx),
            (Page::Overview, Some(f), Some(s)) => self.overview(f, l, s, en, cx),
            (Page::Power | Page::Display, Some(f), Some(s)) => self.controls(f, l, s, en, cx),
            (Page::Diagnosis, Some(f), Some(s)) => self.diagnosis(f, l, s, en, cx),
            _ => stack()
                .child(heading(tr(en, "暂无设备读数", "No device readings")))
                .child(btn(
                    cx,
                    "configure",
                    tr(en, "打开连接设置", "Connection settings"),
                    |this, _, cx| this.navigate(Page::Settings, cx),
                )),
        };
        // Keep the list's scroll offset separate from the review it opens.
        let scroll_id = if review_footer.is_some() {
            "review"
        } else {
            "content"
        };
        div()
            .size_full()
            .h_flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_sm()
            .child(nav)
            .child(
                shell
                    .child(
                        div()
                            .id((scroll_id, self.page as usize))
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .child(content.pr_3().pb_4()),
                    )
                    .children(review_footer),
            )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod ui_tests;
