// Only the explicit offline demo has synthetic readings.
use crate::design::{
    self, Palette, Tone, banner, brand_mark, card, metric_tile, port_badge, port_utilization_bar,
    power_bus_bar, status_pill, tag_pill, telemetry_chart, tnum,
};
use crate::history::Point as ReadingPoint;
use crate::{CloseWindow, Desktop, Reading};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ElementExt, Icon, Selectable, Sizable, StyledExt, Theme, ThemeMode,
    button::{Button, ButtonGroup, ButtonVariants},
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::Instant;

/// Follow the OS appearance unless one was picked. Sync on open too: changes made while no
/// window was open had no observer.
pub(crate) fn follow_system_appearance<V: 'static>(
    desktop: &Entity<Desktop>,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Subscription {
    let desktop = desktop.clone();
    let sync = move |window: &mut Window, cx: &mut App| {
        if desktop.read(cx).appearance.is_none() {
            Theme::sync_system_appearance(Some(window), cx);
        }
    };
    sync(window, cx);
    cx.observe_window_appearance(window, move |_, window, cx| sync(window, cx))
}

pub struct Panel {
    desktop: Entity<Desktop>,
    focus: FocusHandle,
    popup: bool,
    scroll_viewport_height: Pixels,
    _subscriptions: Vec<Subscription>,
}

impl Panel {
    pub fn new(
        desktop: Entity<Desktop>,
        popup: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut subscriptions = vec![cx.observe(&desktop, |_, _, cx| cx.notify())];
        if popup {
            let state = desktop.clone();
            subscriptions.push(cx.observe_window_activation(window, move |_, window, cx| {
                if !window.is_window_active() {
                    state.update(cx, |desktop, _| {
                        desktop.last_dismissed = Some(Instant::now())
                    });
                    window.remove_window();
                }
            }));
        }
        subscriptions.push(follow_system_appearance(&desktop, window, cx));
        Self {
            desktop,
            focus,
            popup,
            scroll_viewport_height: px(0.),
            _subscriptions: subscriptions,
        }
    }

    /// Size the popup so its scroll area fits the content, capped at the screen bottom. The
    /// rest of the window (header, footer, padding, gaps) is whatever the scroll area isn't.
    fn fit_popup(&self, content_height: Pixels, window: &mut Window, cx: &mut App) {
        let natural = window.viewport_size().height - self.scroll_viewport_height + content_height;
        let available = window
            .display(cx)
            .map(|display| display.visible_bounds().bottom() - window.bounds().top() - px(8.))
            .unwrap_or(natural);
        let height = natural.min(available);
        if (window.viewport_size().height - height).abs() > px(1.) {
            window.defer(cx, move |window, _| {
                window.resize(size(window.viewport_size().width, height));
            });
        }
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        let desktop = self.desktop.read(cx);
        let text = |zh, en| desktop.text(zh, en);
        let live = &desktop.live;
        let en = desktop.is_english();
        let snap = live.snapshot.as_ref();
        let facts = live.facts.as_ref();
        let have_data = desktop.demo || snap.is_some();

        let (status_label, status_tone, show_dot) = if desktop.demo {
            match desktop.status {
                Reading::Current => (text("演示数据", "Demo live"), Tone::Brand, true),
                Reading::Stale => (text("演示 · 过期", "Demo · Stale"), Tone::Warn, true),
                Reading::Offline => (text("演示 · 离线", "Demo · Offline"), Tone::Danger, true),
            }
        } else if live.asleep {
            (text("已休眠", "Suspended"), Tone::Neutral, false)
        } else if !live.failure.is_empty() {
            (text("离线", "Offline"), Tone::Danger, true)
        } else if live.online() {
            (text("在线", "Online"), Tone::Ok, true)
        } else if live.pending > 0 {
            (text("连接中", "Connecting"), Tone::Warn, true)
        } else if !live.configured {
            (text("待配置", "Set up"), Tone::Info, false)
        } else {
            (text("数据过期", "Stale"), Tone::Warn, true)
        };

        let title = if desktop.demo {
            text("小电拼 2838", "CoCan 2838")
        } else {
            live.profile()
                .map(|pr| pr.name.as_str())
                .or_else(|| {
                    facts.map(|f| {
                        if en {
                            f.friendly_name_en.as_str()
                        } else {
                            f.friendly_name_zh.as_deref().unwrap_or(&f.friendly_name_en)
                        }
                    })
                })
                .unwrap_or("CandySign")
        }
        .to_owned();

        let family = if desktop.demo {
            "CP-02S".to_owned()
        } else {
            facts.map(|f| f.product_family.clone()).unwrap_or_default()
        };

        let subtitle = if desktop.demo {
            text("离线演示面板 · 非真实设备", "Offline demo · Synthetic").to_owned()
        } else {
            snap.map(|s| {
                format!(
                    "{} · {}",
                    text("更新", "Read"),
                    crate::console::stamp(s.time)
                )
            })
            .unwrap_or_else(|| text("设备电源监控", "Power telemetry monitor").into())
        };

        let total = desktop.total_watts();
        let budget = if desktop.demo {
            160
        } else {
            facts.map_or(0, |f| f.max_power_budget)
        };
        let load_pct = if budget > 0 {
            (total / f64::from(budget) * 100.).clamp(0., 100.)
        } else {
            0.
        };
        let selected = desktop.selected_port;
        let retained = desktop.status != Reading::Current;
        let n = if desktop.demo {
            5
        } else {
            snap.map_or(0, |s| s.ports.len())
        };
        let charging_count = if desktop.demo {
            2
        } else {
            snap.map_or(0, |s| s.ports.iter().filter(|port| port.charging).count())
        };

        let bus_segments: Vec<(usize, f64)> = (0..n).map(|i| (i, desktop.watts(i))).collect();

        let temp_mode_label = if desktop.demo {
            text("温控优先", "Temp priority")
        } else {
            match snap.and_then(|s| s.temperature) {
                Some(0) => text("功率优先", "Power priority"),
                Some(1) => text("温度优先", "Temp priority"),
                _ => "—",
            }
        };

        let panel_ref = cx.entity().downgrade();

        // Build port rows inside a single elevated surface card
        let mut ports_card = card(&p).overflow_hidden();
        for index in 0..n {
            let port = snap.map(|s| &s.ports[index]);
            let name = facts
                .and_then(|f| f.ports.get(index))
                .map(|sp| sp.name.clone())
                .unwrap_or_else(|| ["A", "C1", "C2", "C3", "C4"][index].to_string());
            let port_max = facts
                .and_then(|f| f.ports.get(index))
                .map(|sp| sp.power)
                .unwrap_or(if index == 0 { 60 } else { 140 });
            let watts = desktop.watts(index);
            let connected = port.map_or((1..=3).contains(&index), |pt| pt.connected);
            let charging = port.map_or((1..=2).contains(&index), |pt| pt.charging);
            let is_selected = selected == Some(index);
            let ch_color = p.port_color(index);

            let raw_device = port
                .map(|pt| pt.name(en))
                .unwrap_or(match index {
                    1 => "MacBook Pro",
                    2 => "iPhone",
                    3 => text("已连接设备", "Connected device"),
                    _ => text("未连接", "Disconnected"),
                })
                .to_owned();
            let device_label = match live
                .profile()
                .and_then(|pr| pr.aliases.get(index))
                .filter(|v| !v.is_empty())
            {
                Some(alias) => format!("{alias} · {raw_device}"),
                None => raw_device,
            };

            let state_text = port.map(|pt| pt.status(en)).unwrap_or_else(|| {
                if charging {
                    text("充电中", "Charging")
                } else if connected {
                    text("已连接 · 未充电", "Connected · Idle")
                } else {
                    text("端口空闲", "Idle")
                }
            });

            // Rich inline electrical preview right in the row subtitle for active ports
            let inline_meta = if charging {
                if let Some(pt) = port {
                    let mut parts = vec![format!(
                        "{:.1} V · {:.2} A",
                        pt.vout_mv / 1000.,
                        pt.iout_ma / 1000.
                    )];
                    if let Some(proto) = &pt.fc_protocol {
                        parts.push(proto.clone());
                    }
                    parts.join(" · ")
                } else {
                    let v = if index == 1 { 20.0 } else { 9.0 };
                    format!("{v:.1} V · {:.2} A · USB PD", watts / v)
                }
            } else {
                state_text.to_owned()
            };

            let row_height = if charging || is_selected {
                px(54.)
            } else {
                px(44.)
            };

            let row_button =
                Button::new(("port", index))
                    .ghost()
                    .w_full()
                    .h(row_height)
                    .px_0()
                    .rounded(px(0.))
                    .when(is_selected, |this| this.bg(p.surface_subtle))
                    .accessibility_label(format!(
                        "{name}, {device_label}, {state_text}, {watts:.1} W"
                    ))
                    .child(
                        div()
                            .h_flex()
                            .w_full()
                            .items_center()
                            .gap(px(10.))
                            .px(px(12.))
                            .child(port_badge(&p, index, name.clone(), charging, connected))
                            .child(
                                div()
                                    .v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_start()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .w_full()
                                            .text_left()
                                            .text_sm()
                                            .font_weight(if charging {
                                                FontWeight::SEMIBOLD
                                            } else if connected {
                                                FontWeight::MEDIUM
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if charging || connected {
                                                p.ink
                                            } else {
                                                p.ink_muted
                                            })
                                            .truncate()
                                            .child(device_label),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .text_left()
                                            .text_xs()
                                            .font_features(tnum())
                                            .text_color(if charging {
                                                p.ink_secondary
                                            } else {
                                                p.ink_muted
                                            })
                                            .truncate()
                                            .child(inline_meta),
                                    ),
                            )
                            .child(
                                div()
                                    .v_flex()
                                    .items_end()
                                    .flex_shrink_0()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(if charging {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::MEDIUM
                                            })
                                            .font_features(tnum())
                                            .text_color(if charging { p.ink } else { p.ink_muted })
                                            .child(format!("{} W", crate::device::power(watts))),
                                    )
                                    .when(charging, |this| {
                                        this.child(port_utilization_bar(
                                            &p, watts, port_max, ch_color,
                                        ))
                                    }),
                            )
                            .child(
                                Icon::new(if is_selected {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .size(px(13.))
                                .text_color(if is_selected { p.brand } else { p.ink_muted }),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.desktop.update(cx, |desktop, cx| {
                            desktop.selected_port = if desktop.selected_port == Some(index) {
                                None
                            } else {
                                Some(index)
                            };
                            cx.notify();
                        });
                    }));

            let mut row_wrap = div()
                .v_flex()
                .w_full()
                .when(index > 0, |this| this.border_t_1().border_color(p.divider))
                .child(row_button);

            // Expanded live port compartment
            if is_selected && let Some(pt) = port {
                let points = live.recent[index].clone();
                let temp_str = pt.die_temperature.as_deref().unwrap_or("—");
                let temp_tone = p.temperature_tone(pt.die_temperature.as_deref());
                let mwh_str = pt
                    .session_charge_mwh
                    .map(|m| {
                        if m >= 1000. {
                            format!("{:.2} Wh", m / 1000.)
                        } else {
                            format!("{m:.0} mWh")
                        }
                    })
                    .unwrap_or_else(|| "—".into());

                let mut detail = div()
                    .v_flex()
                    .w_full()
                    .bg(p.surface_subtle)
                    .border_t_1()
                    .border_color(p.divider)
                    .px(px(12.))
                    .py(px(10.))
                    .gap(px(8.))
                    .child(
                        div()
                            .h_flex()
                            .gap(px(6.))
                            .child(metric_tile(
                                &p,
                                text("电压", "Voltage"),
                                format!("{:.2} V", pt.vout_mv / 1000.),
                                None,
                            ))
                            .child(metric_tile(
                                &p,
                                text("电流", "Current"),
                                format!("{:.2} A", pt.iout_ma / 1000.),
                                None,
                            ))
                            .child(metric_tile(
                                &p,
                                text("本次电量", "Session"),
                                mwh_str,
                                Some(ch_color),
                            )),
                    )
                    .child(
                        div()
                            .h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(tag_pill(
                                &p,
                                if pt.fc_protocol.is_some() {
                                    Tone::Info
                                } else {
                                    Tone::Neutral
                                },
                                pt.fc_protocol.as_deref().unwrap_or("—").to_owned(),
                            ))
                            .child(tag_pill(
                                &p,
                                temp_tone,
                                format!("{} {}", text("温度", "Temp"), temp_str),
                            ))
                            .child(tag_pill(
                                &p,
                                Tone::Neutral,
                                format!("{} {} W", text("上限", "Max"), port_max),
                            )),
                    );

                if points.len() > 1 {
                    let from = points[0].at;
                    let until = points.last().unwrap().at;
                    detail = detail
                        .child(telemetry_chart(
                            &p,
                            vec![(points, ch_color)],
                            from,
                            until,
                            62.,
                            true,
                        ))
                        .child(
                            div()
                                .h_flex()
                                .justify_between()
                                .text_xs()
                                .font_features(tnum())
                                .text_color(p.ink_muted)
                                .child(crate::console::stamp(from))
                                .child(crate::console::stamp(until)),
                        );
                } else {
                    detail = detail.child(
                        div()
                            .text_xs()
                            .text_color(p.ink_muted)
                            .child(text("正在收集样本…", "Collecting samples…")),
                    );
                }
                row_wrap = row_wrap.child(detail);
            }

            // Expanded demo port compartment
            if is_selected && desktop.demo {
                let readings: Vec<ReadingPoint> = [0.78, 0.84, 0.91, 0.87, 0.96, 0.94, 1.0]
                    .into_iter()
                    .enumerate()
                    .map(|(i, factor)| ReadingPoint {
                        at: i as i64 * 30,
                        watts: watts * factor,
                        segment: 1,
                    })
                    .collect();
                let v = if index == 1 { 20.0 } else { 9.0 };
                let (v_str, a_str) = if charging {
                    (format!("{v:.2} V"), format!("{:.2} A", watts / v))
                } else {
                    ("— V".into(), "— A".into())
                };
                row_wrap = row_wrap.child(
                    div()
                        .v_flex()
                        .w_full()
                        .bg(p.surface_subtle)
                        .border_t_1()
                        .border_color(p.divider)
                        .px(px(12.))
                        .py(px(10.))
                        .gap(px(8.))
                        .child(
                            div()
                                .h_flex()
                                .gap(px(6.))
                                .child(metric_tile(&p, text("电压", "Voltage"), v_str, None))
                                .child(metric_tile(&p, text("电流", "Current"), a_str, None))
                                .child(metric_tile(
                                    &p,
                                    text("端口上限", "Max"),
                                    format!("{port_max} W"),
                                    Some(ch_color),
                                )),
                        )
                        .child(telemetry_chart(
                            &p,
                            vec![(readings, ch_color)],
                            0,
                            180,
                            62.,
                            true,
                        ))
                        .child(
                            div()
                                .h_flex()
                                .justify_between()
                                .text_xs()
                                .text_color(p.ink_muted)
                                .child(text("样本 1 → 7", "Samples 1 → 7"))
                                .child(text("合成演示 · 非真实历史", "Synthetic · Not history")),
                        ),
                );
            }

            ports_card = ports_card.child(row_wrap);
        }

        // Active port chips under the segmented bus bar
        let mut active_chips = div().h_flex().flex_wrap().items_center().gap(px(8.));
        let mut any_active_chip = false;
        for index in 0..n {
            let w = desktop.watts(index);
            if w > 0.05 {
                any_active_chip = true;
                let name = facts
                    .and_then(|f| f.ports.get(index))
                    .map(|sp| sp.name.clone())
                    .unwrap_or_else(|| ["A", "C1", "C2", "C3", "C4"][index].to_string());
                active_chips = active_chips.child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap(px(4.))
                        .text_xs()
                        .font_features(tnum())
                        .text_color(p.ink_secondary)
                        .child(
                            div()
                                .w(px(6.))
                                .h(px(6.))
                                .rounded(px(999.))
                                .bg(p.port_color(index)),
                        )
                        .child(format!("{name} {} W", crate::device::power(w))),
                );
            }
        }

        let summary_pill = if !have_data {
            status_pill(&p, status_tone, status_label, false)
        } else if retained {
            status_pill(
                &p,
                Tone::Warn,
                text("上次读数 · 非实时", "Last reading · Not live"),
                false,
            )
        } else if charging_count > 0 {
            let label = if en {
                format!("{charging_count}/{n} charging")
            } else {
                format!("{charging_count}/{n} 充电中")
            };
            status_pill(&p, Tone::Brand, label, true)
        } else {
            status_pill(&p, Tone::Neutral, text("全部空闲", "All idle"), false)
        };

        let hero_card = card(&p)
            .p(px(14.))
            .gap(px(10.))
            .child(
                div()
                    .h_flex()
                    .items_end()
                    .justify_between()
                    .gap(px(8.))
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
                                    .text_color(p.ink)
                                    .child(if have_data {
                                        crate::device::power(total)
                                    } else {
                                        "—".into()
                                    }),
                            )
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.ink_muted)
                                    .child("W"),
                            )
                            .when(have_data && budget > 0, |this| {
                                this.child(
                                    div()
                                        .pl(px(4.))
                                        .text_xs()
                                        .text_color(p.ink_muted)
                                        .child(format!("/ {budget} W · {load_pct:.0}%")),
                                )
                            }),
                    )
                    .child(summary_pill),
            )
            .when(have_data, |this| {
                this.child(power_bus_bar(
                    &p,
                    bus_segments,
                    f64::from(budget.max(1)),
                    9.,
                ))
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(if any_active_chip {
                            active_chips
                        } else {
                            div()
                                .text_xs()
                                .text_color(p.ink_muted)
                                .child(format!("{} {budget} W", text("额定总功率", "Rated")))
                        })
                        .child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap(px(4.))
                                .text_xs()
                                .text_color(p.ink_muted)
                                .child(
                                    Icon::new(IconName::Thermometer)
                                        .size(px(11.))
                                        .text_color(p.ink_muted),
                                )
                                .child(temp_mode_label),
                        ),
                )
            });

        let retained_banner = retained.then(|| {
            let (tone, icon, msg) = if desktop.demo {
                (
                    Tone::Warn,
                    IconName::TriangleAlert,
                    text(
                        "模拟异常状态，保留上次读数。",
                        "Simulated state. Last readings retained.",
                    )
                    .to_owned(),
                )
            } else if !live.failure.is_empty() {
                (Tone::Danger, IconName::WifiOff, live.failure.clone())
            } else if !have_data && live.pending == 0 {
                (
                    Tone::Info,
                    IconName::Info,
                    if live.note.is_empty() {
                        text(
                            "在控制中心配置设备 MCP 地址后开始监控。",
                            "Configure your MCP endpoint in Control center.",
                        )
                        .to_owned()
                    } else {
                        live.note.clone()
                    },
                )
            } else if !have_data {
                (
                    Tone::Warn,
                    IconName::RotateCw,
                    text("正在连接设备…", "Connecting to charger…").to_owned(),
                )
            } else {
                (
                    Tone::Warn,
                    IconName::Clock,
                    text("读数已过期，等待下次刷新。", "Readings are stale.").to_owned(),
                )
            };
            banner(&p, tone, icon, msg, None)
        });

        div()
            .v_flex()
            .size_full()
            .track_focus(&self.focus)
            .bg(p.canvas)
            .text_color(p.ink)
            .text_sm()
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            // Header
            .child(
                div()
                    .h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .pt(px(14.))
                    .pb(px(10.))
                    .child(brand_mark(&p, 32.))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.ink)
                                            .truncate()
                                            .child(title),
                                    )
                                    .when(!family.is_empty(), |this| {
                                        this.child(tag_pill(&p, Tone::Neutral, family))
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_features(tnum())
                                    .text_color(p.ink_muted)
                                    .truncate()
                                    .child(subtitle),
                            ),
                    )
                    .child(status_pill(&p, status_tone, status_label, show_dot)),
            )
            // Scrollable telemetry body
            .child(
                div()
                    .id("panel-content")
                    .flex_1()
                    .min_h_0()
                    .when(self.popup, |this| {
                        let panel_ref = panel_ref.clone();
                        this.on_prepaint(move |bounds, _, cx| {
                            let _ = panel_ref.update(cx, |panel, _| {
                                panel.scroll_viewport_height = bounds.size.height
                            });
                        })
                    })
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .v_flex()
                            .px(px(14.))
                            .pb(px(12.))
                            .gap(px(10.))
                            .when(self.popup, |this| {
                                this.on_prepaint(move |bounds, window, cx| {
                                    let _ = panel_ref.update(cx, |panel, cx| {
                                        panel.fit_popup(bounds.size.height, window, cx)
                                    });
                                })
                            })
                            .child(hero_card)
                            .children(retained_banner)
                            .when(n > 0, |this| this.child(ports_card)),
                    ),
            )
            // Tactile Footer Dock
            .child(
                div()
                    .h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(4.))
                    .px(px(10.))
                    .py(px(8.))
                    .bg(p.surface_subtle)
                    .border_t_1()
                    .border_color(p.hairline)
                    .child(
                        Button::new("refresh-demo")
                            .ghost()
                            .small()
                            .icon(IconName::RotateCw)
                            .label(if desktop.demo {
                                text("刷新演示", "Refresh")
                            } else if live.pending != 0 {
                                text("读取中…", "Working…")
                            } else {
                                text("刷新", "Refresh")
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.desktop.update(cx, |desktop, cx| desktop.refresh(cx))
                            })),
                    )
                    .when(!desktop.demo && live.facts.is_some(), |r| {
                        r.child(
                            Button::new("quick-scenes")
                                .ghost()
                                .small()
                                .icon(IconName::Layers)
                                .label(text("场景", "Scenes"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let _ = Desktop::show_console(&this.desktop, true, cx);
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("settings")
                            .ghost()
                            .small()
                            .icon(IconName::Settings)
                            .label(if desktop.demo {
                                text("设置", "Settings")
                            } else {
                                text("控制中心", "Console")
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Err(error) = Desktop::show_settings(&this.desktop, cx) {
                                    eprintln!("CandySign: {error}");
                                }
                            })),
                    )
                    .child(
                        Button::new("quit")
                            .ghost()
                            .small()
                            .label(text("退出", "Quit"))
                            .on_click(|_, _, cx| cx.quit()),
                    ),
            )
    }
}

pub struct Settings {
    console: Option<Entity<crate::console::Console>>,
    desktop: Entity<Desktop>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Settings {
    pub fn new(desktop: Entity<Desktop>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let subscriptions = vec![
            cx.observe(&desktop, |_, _, cx| cx.notify()),
            follow_system_appearance(&desktop, window, cx),
        ];
        let console = (!desktop.read(cx).demo)
            .then(|| cx.new(|cx| crate::console::Console::new(desktop.clone(), window, cx)));
        Self {
            console,
            desktop,
            focus,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(console) = &self.console {
            return div()
                .size_full()
                .track_focus(&self.focus)
                .on_action(|_: &CloseWindow, window, _| window.remove_window())
                .child(console.clone());
        }
        let p = Palette::of(cx);
        let desktop = self.desktop.read(cx);
        let text = |zh, en| desktop.text(zh, en);

        let mut appearances = ButtonGroup::new("appearance-options").small();
        for (index, (label, mode)) in [
            (text("跟随系统", "System"), None),
            (text("浅色", "Light"), Some(ThemeMode::Light)),
            (text("深色", "Dark"), Some(ThemeMode::Dark)),
        ]
        .into_iter()
        .enumerate()
        {
            appearances = appearances.child(
                Button::new(("appearance", index))
                    .small()
                    .label(label)
                    .selected(desktop.appearance == mode)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.desktop.update(cx, |desktop, cx| {
                            desktop.appearance = mode;
                            if let Some(mode) = mode {
                                Theme::change(mode, Some(window), cx);
                            } else {
                                Theme::sync_system_appearance(Some(window), cx);
                            }
                            cx.notify();
                        });
                    })),
            );
        }

        let mut languages = ButtonGroup::new("language-options").small();
        for (index, (label, language)) in [
            (text("跟随系统", "System"), None),
            ("简体中文", Some(false)),
            ("English", Some(true)),
        ]
        .into_iter()
        .enumerate()
        {
            languages = languages.child(
                Button::new(("language", index))
                    .label(label)
                    .selected(desktop.language == language)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.desktop.update(cx, |desktop, cx| {
                            desktop.language = language;
                            window.set_window_title(desktop.settings_title());
                            desktop.notify_status(cx);
                        });
                    })),
            );
        }

        let mut states = ButtonGroup::new("status-options").small();
        for (index, (label, status)) in [
            (text("示例读数", "Sample"), Reading::Current),
            (text("已过期", "Stale"), Reading::Stale),
            (text("离线", "Offline"), Reading::Offline),
        ]
        .into_iter()
        .enumerate()
        {
            states = states.child(
                Button::new(("status", index))
                    .small()
                    .label(label)
                    .selected(desktop.status == status)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.desktop.update(cx, |desktop, cx| {
                            desktop.status = status;
                            desktop.notify_status(cx);
                        });
                    })),
            );
        }

        let pref_row = |label: &'static str, control: ButtonGroup| {
            div()
                .h_flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .py(px(10.))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.ink)
                        .child(label),
                )
                .child(control)
        };

        div()
            .v_flex()
            .size_full()
            .p(px(20.))
            .gap(px(14.))
            .track_focus(&self.focus)
            .bg(p.canvas)
            .text_color(p.ink)
            .text_sm()
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .child(
                div()
                    .h_flex()
                    .items_center()
                    .gap(px(10.))
                    .child(brand_mark(&p, 34.))
                    .child(
                        div()
                            .v_flex()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(text("演示设置", "Demo settings")),
                            )
                            .child(div().text_xs().text_color(p.ink_muted).child(text(
                                "当前为离线演示模式，仅影响本次运行。",
                                "Offline demo readings only. Settings apply to this session.",
                            ))),
                    ),
            )
            .child(
                card(&p)
                    .px(px(14.))
                    .py(px(4.))
                    .child(pref_row(text("外观", "Appearance"), appearances))
                    .child(
                        div()
                            .border_t_1()
                            .border_color(p.divider)
                            .child(pref_row(text("语言", "Language"), languages)),
                    )
                    .child(
                        div()
                            .border_t_1()
                            .border_color(p.divider)
                            .child(pref_row(text("模拟状态", "Simulated state"), states)),
                    ),
            )
            .child(design::banner(
                &p,
                Tone::Info,
                IconName::Info,
                text(
                    "以默认模式启动（不带 --demo）即可在控制中心连接真实小电拼。",
                    "Restart without --demo to connect your charger in Control center.",
                ),
                None,
            ))
            .child(div().flex_1())
            .child(
                div()
                    .h_flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("open-panel")
                            .small()
                            .label(text("打开面板", "Open panel"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Err(error) = Desktop::show_panel(&this.desktop, false, cx) {
                                    eprintln!("CandySign: {error}");
                                }
                            })),
                    )
                    .child(
                        Button::new("done")
                            .small()
                            .primary()
                            .label(text("完成", "Done"))
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }
}
