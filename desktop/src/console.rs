use crate::design::{
    Palette, Tone, banner, brand_mark, card, port_badge, port_utilization_bar, power_bus_bar,
    section_header, sparkline, status_pill, tag_pill, telemetry_chart, tnum,
};
use crate::{
    Desktop,
    device::{self, Action as Control, Facts, Sample, tr},
    diagnostics,
    history::Point as ReadingPoint,
    mcp::now,
    monitor::Monitor,
    service::{Approval, Request},
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable, Icon, Selectable, Sizable, StyledExt, Theme, ThemeMode,
    button::{Button, ButtonVariants},
    input::{Input, InputState},
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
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
    p: &Palette,
    lines: Vec<(Vec<ReadingPoint>, Hsla)>,
    from: i64,
    until: i64,
    height: f32,
) -> impl IntoElement {
    telemetry_chart(p, lines, from, until, height, true)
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

fn heading(p: &Palette, label: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.ink)
        .child(label.into())
}

fn hint(p: &Palette, label: impl Into<SharedString>) -> Div {
    div().text_xs().text_color(p.ink_muted).child(label.into())
}

fn line(p: &Palette, label: impl Into<SharedString>, value: impl Into<SharedString>) -> Div {
    div()
        .h_flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .justify_between()
        .border_b_1()
        .border_color(p.divider)
        .py(px(8.))
        .child(
            div()
                .text_sm()
                .text_color(p.ink_secondary)
                .child(label.into()),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .font_features(tnum())
                .text_color(p.ink)
                .child(value.into()),
        )
}

fn row() -> Div {
    div().h_flex().items_center().gap_2().flex_wrap()
}

fn stack() -> Div {
    div().v_flex().gap(px(14.)).w_full()
}

fn color(index: usize, p: &Palette) -> Hsla {
    p.port_color(index)
}

fn page_subtitle(page: Page, en: bool) -> &'static str {
    match page {
        Page::Overview => tr(
            en,
            "五端口实时电气遥测与功率总线负载",
            "Real-time five-port telemetry and bus load",
        ),
        Page::Power => tr(
            en,
            "安全确认后下发端口开关、策略与配额",
            "Reviewed port switches, charging strategy, and watt budgets",
        ),
        Page::History => tr(
            en,
            "按时间窗口回看功率曲线、会话电量与操作前后对比",
            "Time-series curves, session energy, and before/after diffs",
        ),
        Page::Diagnosis => tr(
            en,
            "固件、无线链路、热态与 PD 线材协商报告",
            "Firmware, Wi-Fi health, thermals, and PD/cable negotiation",
        ),
        Page::Display => tr(
            en,
            "配置机身状态屏亮度、优先内容与待机动画",
            "Configure on-device OLED brightness, mode, and idle visuals",
        ),
        Page::Events => tr(
            en,
            "插拔、充电、协议跳变与控制操作记录",
            "Plug, charge, protocol, thermal, and command event stream",
        ),
        Page::Scenes => tr(
            en,
            "一键编排并预览多步骤供电与屏显组合",
            "Compose and review multi-step power and display presets",
        ),
        Page::Rules => tr(
            en,
            "按时间或端口状态自动提醒、建议或受控执行场景",
            "Schedule or trigger alerts, suggestions, or armed scenes",
        ),
        Page::Extensions => tr(
            en,
            "只读局域网/MQTT 遥测预览、悬浮组件与快捷指令",
            "Read-only LAN/MQTT feeds, floating HUD, and shortcuts",
        ),
        Page::Settings => tr(
            en,
            "管理已保存设备、安全凭据与界面偏好",
            "Saved chargers, OS keychain credentials, and preferences",
        ),
    }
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

    pub fn connection_tone(&self) -> Tone {
        if self.live.asleep {
            Tone::Neutral
        } else if !self.live.failure.is_empty() {
            Tone::Danger
        } else if self.live.online() {
            Tone::Ok
        } else if self.live.pending > 0 {
            Tone::Warn
        } else if !self.live.configured {
            Tone::Info
        } else {
            Tone::Warn
        }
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

    fn settings(&self, p: &Palette, d: &Desktop, cx: &Context<Self>) -> Div {
        let t = |z, e| d.text(z, e);
        let l = &d.live;

        let mut language = row();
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

        let mut appearance = row();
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
            for (i, port) in f.ports.iter().enumerate() {
                tray = tray.child(
                    btn(cx, ("tray", i), port.name.clone(), move |this, _, cx| {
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
            "输入设备的专属 HTTPS MCP 地址。验证成功后仅存入系统凭据库，历史记录保存在本机。",
            "Enter your device's HTTPS MCP URL. Verified credentials go to the OS keychain; history stays local.",
        );
        let address = Input::new(&self.endpoint)
            .id("endpoint")
            .aria_label("HTTPS MCP URL");

        let mcp_card = card(p)
            .p(px(16.))
            .gap(px(12.))
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .justify_between()
                    .gap(px(10.))
                    .child(section_header(
                        p,
                        IconName::ShieldCheck,
                        t("MCP 设备连接", "MCP device connection"),
                        Some(description.into()),
                    ))
                    .child(tag_pill(
                        p,
                        if l.tools.is_empty() {
                            Tone::Neutral
                        } else {
                            Tone::Ok
                        },
                        format!("{} {}", l.tools.len(), t("个可用工具", "tools")),
                    )),
            )
            .child(
                row()
                    .child(div().flex_1().min_w(px(220.)).child(address))
                    .child(connect),
            );

        let pref_row = |title: &'static str, sub: &'static str, control: Div| {
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .py(px(10.))
                .child(
                    div()
                        .v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.ink)
                                .child(title),
                        )
                        .child(hint(p, sub)),
                )
                .child(control)
        };

        let prefs_card = card(p)
            .p(px(16.))
            .gap(px(4.))
            .child(div().pb(px(6.)).child(section_header(
                p,
                IconName::Settings,
                t("界面与计量偏好", "Interface & metering preferences"),
                None,
            )))
            .child(pref_row(
                t("菜单栏读数", "Menu bar readout"),
                t(
                    "选择在状态栏常驻显示的功率来源",
                    "Choose which power figure sits in the menu bar",
                ),
                tray,
            ))
            .child(div().border_t_1().border_color(p.divider).child(pref_row(
                t("界面语言", "Language"),
                t(
                    "默认跟随系统语言，可随时切换",
                    "Follows OS locale by default",
                ),
                language,
            )))
            .child(div().border_t_1().border_color(p.divider).child(pref_row(
                t("外观主题", "Appearance"),
                t(
                    "自动适配系统深浅色或固定外观",
                    "Match system or lock light/dark",
                ),
                appearance,
            )))
            .child(
                div().border_t_1().border_color(p.divider).child(pref_row(
                    t("电价估算 · 每 kWh", "Electricity rate · per kWh"),
                    t(
                        "设为 0 关闭输出侧电费估算",
                        "Set 0 to hide output-side cost estimate",
                    ),
                    row()
                        .child(div().w(px(120.)).child(Input::new(&self.price).small()))
                        .child(save_price),
                )),
            );

        stack()
            .child(self.devices(p, l, d.is_english(), cx))
            .child(mcp_card)
            .child(prefs_card)
    }

    fn overview(
        &self,
        p: &Palette,
        f: &Facts,
        l: &Monitor,
        s: &Sample,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let charging_n = s.ports.iter().filter(|pt| pt.charging).count();
        let connected_n = s.ports.iter().filter(|pt| pt.connected).count();
        let total = s.total();
        let pct = (100. * total / f64::from(f.max_power_budget.max(1))).clamp(0., 100.);
        let segments: Vec<(usize, f64)> = s
            .ports
            .iter()
            .enumerate()
            .map(|(i, pt)| (i, pt.watts()))
            .collect();

        let temp_label = match s.temperature {
            Some(0) => Some((tr(en, "功率优先", "Power priority"), Tone::Brand)),
            Some(1) => Some((tr(en, "温度优先", "Temp priority"), Tone::Info)),
            _ => None,
        };

        let mut active_legend = div().h_flex().flex_wrap().items_center().gap(px(10.));
        let mut any_active = false;
        for (i, (spec, pt)) in f.ports.iter().zip(&s.ports).enumerate() {
            if pt.watts() > 0.05 {
                any_active = true;
                active_legend = active_legend.child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap(px(5.))
                        .text_xs()
                        .font_features(tnum())
                        .text_color(p.ink_secondary)
                        .child(
                            div()
                                .w(px(7.))
                                .h(px(7.))
                                .rounded(px(999.))
                                .bg(p.port_color(i)),
                        )
                        .child(format!("{} {} W", spec.name, device::power(pt.watts()))),
                );
            }
        }

        let hero = card(p)
            .p(px(18.))
            .gap(px(12.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_end()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .h_flex()
                            .items_baseline()
                            .gap(px(6.))
                            .font_features(tnum())
                            .child(
                                div()
                                    .text_3xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink)
                                    .child(device::power(total)),
                            )
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.ink_muted)
                                    .child("W"),
                            )
                            .child(
                                div()
                                    .pl(px(4.))
                                    .text_sm()
                                    .text_color(p.ink_muted)
                                    .child(format!("/ {} W", f.max_power_budget)),
                            )
                            .child(tag_pill(
                                p,
                                if pct >= 85. {
                                    Tone::Warn
                                } else {
                                    Tone::Neutral
                                },
                                format!("{pct:.0}%"),
                            )),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .children(temp_label.map(|(lbl, tone)| tag_pill(p, tone, lbl)))
                            .child(status_pill(
                                p,
                                if charging_n > 0 {
                                    Tone::Ok
                                } else {
                                    Tone::Neutral
                                },
                                format!(
                                    "{charging_n} / {} {}",
                                    f.ports.len(),
                                    tr(en, "充电中", "charging")
                                ),
                                charging_n > 0,
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .font_features(tnum())
                                    .text_color(p.ink_muted)
                                    .child(stamp(s.time)),
                            ),
                    ),
            )
            .child(power_bus_bar(
                p,
                segments,
                f64::from(f.max_power_budget.max(1)),
                12.,
            ))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(if any_active {
                        active_legend
                    } else {
                        hint(
                            p,
                            tr(en, "当前无主动功率输出", "No active power draw right now"),
                        )
                    })
                    .child(hint(
                        p,
                        format!(
                            "{connected_n} {} · {} {} W",
                            tr(en, "个已接入", "connected"),
                            f.product_family,
                            f.max_power_budget
                        ),
                    )),
            );

        let mut port_list = card(p).overflow_hidden().child(
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .px(px(16.))
                .py(px(11.))
                .bg(p.surface_subtle)
                .border_b_1()
                .border_color(p.divider)
                .child(section_header(
                    p,
                    IconName::Zap,
                    tr(en, "五端口实时遥测", "Live port telemetry"),
                    None,
                ))
                .child(hint(
                    p,
                    tr(
                        en,
                        "通道 · 设备与协议 · 近期走势 · 输出",
                        "Channel · Protocol · Trend · Output",
                    ),
                )),
        );

        for (i, (spec, pt)) in f.ports.iter().zip(&s.ports).enumerate() {
            let ch = color(i, p);
            let alias = l
                .profile()
                .and_then(|v| v.aliases.get(i))
                .filter(|a| !a.is_empty());
            let device_name = pt.name(en).to_owned();

            let mut pills = div().h_flex().flex_wrap().items_center().gap(px(6.));
            if pt.connected {
                pills = pills.child(
                    div()
                        .text_xs()
                        .font_features(tnum())
                        .text_color(p.ink_secondary)
                        .child(format!(
                            "{:.2} V × {:.2} A",
                            pt.vout_mv / 1000.,
                            pt.iout_ma / 1000.
                        )),
                );
                if let Some(protocol) = &pt.fc_protocol {
                    pills = pills.child(tag_pill(p, Tone::Info, protocol.clone()));
                }
                if let Some(temp) = &pt.die_temperature {
                    pills = pills.child(tag_pill(p, p.temperature_tone(Some(temp)), temp.clone()));
                }
                if let Some(mwh) = pt.session_charge_mwh {
                    let energy = if mwh >= 1000. {
                        format!("{:.2} Wh", mwh / 1000.)
                    } else {
                        format!("{mwh:.0} mWh")
                    };
                    pills = pills.child(tag_pill(p, Tone::Neutral, energy));
                }
            } else {
                pills = pills.child(hint(p, pt.status(en)));
            }

            let name_row = div()
                .h_flex()
                .items_center()
                .gap(px(6.))
                .when_some(alias, |this, a| {
                    this.child(tag_pill(p, Tone::Brand, a.clone()))
                })
                .child(
                    div()
                        .text_sm()
                        .font_weight(if pt.charging {
                            FontWeight::SEMIBOLD
                        } else if pt.connected {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if pt.connected { p.ink } else { p.ink_muted })
                        .truncate()
                        .child(device_name),
                )
                .when(pt.connected && !pt.charging, |this| {
                    this.child(tag_pill(p, Tone::Neutral, pt.status(en)))
                });

            let power_col = div()
                .v_flex()
                .items_end()
                .flex_shrink_0()
                .w(px(92.))
                .gap(px(4.))
                .child(
                    div()
                        .text_base()
                        .font_weight(if pt.charging {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .font_features(tnum())
                        .text_color(if pt.charging { p.ink } else { p.ink_muted })
                        .child(format!("{} W", device::power(pt.watts()))),
                )
                .when(pt.charging, |this| {
                    this.child(port_utilization_bar(p, pt.watts(), spec.power, ch))
                })
                .child(
                    div()
                        .text_xs()
                        .font_features(tnum())
                        .text_color(p.ink_muted)
                        .child(format!("{} {} W", tr(en, "上限", "Max"), spec.power)),
                );

            let row_pad = if pt.connected { px(12.) } else { px(9.) };

            port_list = port_list.child(
                div()
                    .h_flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(row_pad)
                    .when(i > 0, |this| this.border_t_1().border_color(p.divider))
                    .hover(|st| st.bg(p.surface_hover))
                    .child(port_badge(
                        p,
                        i,
                        spec.name.clone(),
                        pt.charging,
                        pt.connected,
                    ))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(name_row)
                            .child(pills),
                    )
                    .when(pt.connected && l.recent[i].len() > 1, |v| {
                        let data = &l.recent[i];
                        v.child(sparkline(
                            p,
                            data.clone(),
                            ch,
                            data[0].at,
                            s.time,
                            124.,
                            26.,
                        ))
                    })
                    .child(power_col),
            );
        }

        let quick_actions = row()
            .child(
                btn(
                    cx,
                    "history",
                    tr(en, "查看历史", "History"),
                    |this, _, cx| this.navigate(Page::History, cx),
                )
                .icon(IconName::ChartLine),
            )
            .child(
                btn(
                    cx,
                    "power",
                    tr(en, "调整供电", "Power controls"),
                    |this, _, cx| this.navigate(Page::Power, cx),
                )
                .icon(IconName::SlidersHorizontal),
            )
            .child(
                btn(
                    cx,
                    "go-diagnosis",
                    tr(en, "充电诊断", "Diagnostics"),
                    |this, _, cx| this.navigate(Page::Diagnosis, cx),
                )
                .icon(IconName::Activity),
            )
            .child(
                btn(
                    cx,
                    "go-display",
                    tr(en, "状态屏", "Display"),
                    |this, _, cx| this.navigate(Page::Display, cx),
                )
                .icon(IconName::Monitor),
            );

        stack().child(hero).child(port_list).child(quick_actions)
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
                    .map(|pt| {
                        controls::AllocationField::new(pt.power, initial.min(pt.power), window, cx)
                    })
                    .collect();
            }
        }

        let p = Palette::of(cx);
        let d = self.desktop.read(cx);
        let en = d.is_english();
        let l = &d.live;

        let active_title = PAGES
            .iter()
            .find(|(pg, _, _)| *pg == self.page)
            .map(|(_, zh, eng)| tr(en, zh, eng))
            .unwrap_or("");

        // Grouped navigation keeping original PAGES indices for ("nav", i) IDs
        let nav_groups: [(&str, &str, &[usize]); 4] = [
            ("监控", "MONITOR", &[0, 2, 3]),
            ("设备", "DEVICE", &[1, 4]),
            ("编排", "AUTOMATE", &[6, 7, 5]),
            ("系统", "SYSTEM", &[8, 9]),
        ];

        let charging_count = l
            .snapshot
            .as_ref()
            .map_or(0, |s| s.ports.iter().filter(|pt| pt.charging).count());

        let mut nav = div()
            .v_flex()
            .w(px(216.))
            .h_full()
            .flex_shrink_0()
            .bg(p.sidebar)
            .border_r_1()
            .border_color(p.hairline)
            // Sidebar Brand Header
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(14.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .child(brand_mark(&p, 28.))
                    .child(
                        div()
                            .v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.ink)
                                    .child("CandySign"),
                            )
                            .child(div().text_xs().text_color(p.ink_muted).child(tr(
                                en,
                                "控制中心",
                                "Control Center",
                            ))),
                    ),
            );

        let mut nav_scroll = div()
            .v_flex()
            .id("sidebar")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .px(px(10.))
            .pb(px(10.))
            .gap(px(12.));

        for (grp_zh, grp_en, indices) in nav_groups {
            let mut grp = div().v_flex().gap(px(2.)).child(
                div()
                    .px(px(10.))
                    .pb(px(3.))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink_muted)
                    .child(tr(en, grp_zh, grp_en)),
            );

            for &i in indices {
                let (page, zh, eng) = PAGES[i];
                let active = self.page == page;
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

                let badge = if page == Page::Overview && charging_count > 0 {
                    Some((format!("{charging_count}"), Tone::Brand))
                } else if page == Page::Rules && l.armed.is_some() {
                    Some((tr(en, "运行", "ARM").to_owned(), Tone::Warn))
                } else {
                    None
                };

                let mut row_inner = div()
                    .h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(9.))
                    .px(px(10.))
                    .child(Icon::new(icon).size(px(14.)).text_color(if active {
                        p.brand
                    } else {
                        p.ink_muted
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_left()
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active { p.ink } else { p.ink_secondary })
                            .truncate()
                            .child(tr(en, zh, eng)),
                    );

                if let Some((lbl, tone)) = badge {
                    let (fg, bg, _) = p.tone_colors(tone);
                    row_inner = row_inner.child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(999.))
                            .bg(bg)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .font_features(tnum())
                            .text_color(fg)
                            .child(lbl),
                    );
                }

                let item = Button::new(("nav", i))
                    .ghost()
                    .w_full()
                    .h(px(32.))
                    .px_0()
                    .rounded(px(8.))
                    .accessibility_label(tr(en, zh, eng))
                    .when(active, |this| {
                        this.bg(p.surface).border_1().border_color(p.hairline)
                    })
                    .child(row_inner)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.navigate(page, cx);
                        cx.notify();
                    }));

                grp = grp.child(item);
            }
            nav_scroll = nav_scroll.child(grp);
        }

        // Sidebar Footer: Live Hardware Heartbeat Card
        let device_title = l
            .facts
            .as_ref()
            .map(|f| {
                l.profile()
                    .map_or_else(|| f.product_family.clone(), |pr| pr.name.clone())
            })
            .unwrap_or_else(|| tr(en, "未连接设备", "No charger").into());

        let footer_card = div()
            .m(px(10.))
            .p(px(11.))
            .rounded(px(10.))
            .bg(p.surface)
            .border_1()
            .border_color(p.hairline)
            .v_flex()
            .gap(px(7.))
            .child(
                div()
                    .v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .truncate()
                            .child(device_title),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.))
                            .child(status_pill(
                                &p,
                                d.connection_tone(),
                                d.connection_status(),
                                l.online() || !l.failure.is_empty(),
                            ))
                            .when_some(
                                l.snapshot.as_ref().zip(l.facts.as_ref()),
                                |this, (s, f)| {
                                    this.child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .font_features(tnum())
                                            .text_color(p.ink_secondary)
                                            .child(format!(
                                                "{} / {} W",
                                                device::power(s.total()),
                                                f.max_power_budget
                                            )),
                                    )
                                },
                            ),
                    ),
            )
            .when_some(l.snapshot.as_ref().zip(l.facts.as_ref()), |this, (s, f)| {
                let segs: Vec<(usize, f64)> = s
                    .ports
                    .iter()
                    .enumerate()
                    .map(|(i, pt)| (i, pt.watts()))
                    .collect();
                this.child(power_bus_bar(
                    &p,
                    segs,
                    f64::from(f.max_power_budget.max(1)),
                    5.,
                ))
            });

        nav = nav.child(nav_scroll).child(footer_card);

        // Main workspace header
        let mut shell = div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(p.canvas)
            .child(
                div()
                    .h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(22.))
                    .py(px(14.))
                    .bg(p.surface)
                    .border_b_1()
                    .border_color(p.hairline)
                    .child(
                        div()
                            .v_flex()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.ink)
                                    .child(active_title),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.ink_muted)
                                    .truncate()
                                    .child(page_subtitle(self.page, en)),
                            ),
                    )
                    .child(
                        div().h_flex().items_center().gap(px(8.)).child(
                            btn(
                                cx,
                                "refresh",
                                if l.pending > 0 {
                                    tr(en, "读取中…", "Working…")
                                } else {
                                    tr(en, "刷新", "Refresh")
                                },
                                |this, _, cx| {
                                    this.desktop.update(cx, |d, cx| d.refresh(cx));
                                },
                            )
                            .icon(IconName::RotateCw)
                            .disabled(l.pending > 0 || !l.configured),
                        ),
                    ),
            );

        // Status / Safety Banner Stack
        let mut banners = div()
            .v_flex()
            .flex_shrink_0()
            .px(px(22.))
            .pt(px(12.))
            .gap(px(8.));
        let mut has_banners = false;

        if let Some((_, rule)) = &l.armed {
            has_banners = true;
            let label = rule
                .scene
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_default();
            banners = banners.child(
                banner(
                    &p,
                    Tone::Warn,
                    IconName::ShieldAlert,
                    format!(
                        "{} · {}",
                        tr(en, "自动执行已授权", "Automation armed"),
                        label
                    ),
                    Some(
                        tr(
                            en,
                            "仅对本次会话生效，随时可一键撤销。",
                            "Active for this session only. Revoke immediately at any time.",
                        )
                        .into(),
                    ),
                )
                .child(btn(
                    cx,
                    "revoke",
                    tr(en, "立即撤销", "Revoke now"),
                    |this, _, cx| {
                        this.desktop.update(cx, |d, cx| {
                            let note = tr(d.is_english(), "已撤销自动执行", "Automation revoked")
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
            has_banners = true;
            banners = banners.child(banner(
                &p,
                Tone::Danger,
                IconName::WifiOff,
                tr(en, "上次读取失败", "Last read failed"),
                Some(l.failure.clone().into()),
            ));
        }

        if !l.online() && l.snapshot.is_some() {
            has_banners = true;
            banners = banners.child(banner(
                &p,
                Tone::Warn,
                IconName::Clock,
                tr(en, "上次读数 · 非实时", "Last reading · Not live"),
                Some(
                    tr(
                        en,
                        "当前处于离线或数据过期状态，写操作已锁定。",
                        "Device is offline or stale. Control writes are locked.",
                    )
                    .into(),
                ),
            ));
        }

        if !l.note.is_empty() {
            has_banners = true;
            banners = banners.child(banner(&p, Tone::Info, IconName::Info, l.note.clone(), None));
        }

        if has_banners {
            shell = shell.child(banners);
        }

        let mut review_footer = None;
        let content = match (self.page, &l.facts, &l.snapshot) {
            (Page::Settings, _, _) => self.settings(&p, d, cx),
            (Page::Extensions, _, _) => self.extensions(&p, l, en, cx),
            (Page::Scenes | Page::Rules, Some(f), _) => {
                if let Some((job, index)) = &self.editor.review {
                    let (details, footer) = self.review_scene(job, *index, f, l, en, cx);
                    review_footer = Some(footer);
                    details
                } else {
                    self.automations(&p, f, l, en, cx)
                }
            }
            (Page::Events, _, _) => self.events(&p, l, en, cx),
            (Page::History, Some(f), _) => self.history(&p, f, l, en, cx),
            (Page::Overview, Some(f), Some(s)) => self.overview(&p, f, l, s, en, cx),
            (Page::Power | Page::Display, Some(f), Some(s)) => self.controls(&p, f, l, s, en, cx),
            (Page::Diagnosis, Some(f), Some(s)) => self.diagnosis(&p, f, l, s, en, cx),
            _ => stack().child(
                card(&p)
                    .p(px(28.))
                    .items_center()
                    .gap(px(12.))
                    .child(brand_mark(&p, 44.))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .child(tr(en, "暂无设备读数", "No device readings yet")),
                    )
                    .child(hint(
                        &p,
                        tr(
                            en,
                            "配置小电拼的 HTTPS MCP 地址后，即可在此实时监控与编排供电。",
                            "Add your charger's HTTPS MCP endpoint to begin live monitoring.",
                        ),
                    ))
                    .child(
                        btn(
                            cx,
                            "configure",
                            tr(en, "打开连接设置", "Connection settings"),
                            |this, _, cx| this.navigate(Page::Settings, cx),
                        )
                        .primary(),
                    ),
            ),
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
            .bg(p.canvas)
            .text_color(p.ink)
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
                            .child(content.px(px(22.)).pt(px(16.)).pb(px(24.))),
                    )
                    .children(review_footer),
            )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod ui_tests;
