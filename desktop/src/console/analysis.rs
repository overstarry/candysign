use super::*;
use crate::design::{metric_tile, well};
use crate::device::tr;

fn duration(seconds: i64) -> String {
    format!(
        "{}h {:02}m {:02}s",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn event_tone(msg: &str) -> Tone {
    let lower = msg.to_ascii_lowercase();
    if lower.contains("失败")
        || lower.contains("failed")
        || lower.contains("离线")
        || lower.contains("offline")
        || lower.contains("warm")
        || lower.contains("热")
        || lower.contains("撤销")
        || lower.contains("revoked")
    {
        Tone::Warn
    } else if lower.contains("开始充电")
        || lower.contains("charging started")
        || lower.contains("接入")
        || lower.contains("connected")
        || lower.contains("在线")
        || lower.contains("online")
    {
        Tone::Ok
    } else if lower.contains("→") || lower.contains("pd") || lower.contains("协议") {
        Tone::Info
    } else {
        Tone::Neutral
    }
}

impl Console {
    pub(super) fn diagnosis(
        &self,
        p: &Palette,
        f: &Facts,
        l: &Monitor,
        s: &Sample,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let _ = cx;
        let t = |z, e| tr(en, z, e);

        let weak_wifi = l.info.rssi.is_some_and(|r| r < -80);
        let wifi_label = format!(
            "Wi-Fi · {} {}",
            t("信道", "Ch"),
            l.info
                .channel
                .map(|n| n.to_string())
                .unwrap_or_else(|| "—".into())
        );

        let hardware_card = card(p)
            .p(px(16.))
            .gap(px(12.))
            .child(section_header(
                p,
                IconName::Cpu,
                t("硬件与无线链路状态", "Hardware & wireless link"),
                None,
            ))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(px(10.))
                    .child(metric_tile(
                        p,
                        t("型号与总预算", "Model & budget"),
                        format!("{} · {} W", f.product_family, f.max_power_budget),
                        None,
                    ))
                    .child(metric_tile(
                        p,
                        t("固件 / FPGA", "Firmware / FPGA"),
                        format!(
                            "{} / {}",
                            l.info.app_version.as_deref().unwrap_or("—"),
                            l.info.fpga_version.as_deref().unwrap_or("—")
                        ),
                        None,
                    ))
                    .child(metric_tile(
                        p,
                        wifi_label,
                        diagnostics::network(&l.info, en),
                        if weak_wifi { Some(p.warn) } else { Some(p.ok) },
                    )),
            );

        let mut content = stack().child(hardware_card);

        for (i, (spec, pt)) in f.ports.iter().zip(&s.ports).enumerate() {
            let temperature = pt.die_temperature.as_deref().unwrap_or("—");
            let temp_tone = p.temperature_tone(pt.die_temperature.as_deref());
            let budget_str = pt
                .power_budget
                .map(|w| format!("{} W", device::power(w)))
                .unwrap_or_else(|| "—".to_owned());
            let vin_str = pt
                .vin_mv
                .map(|mv| format!("{:.2} V", mv / 1000.))
                .unwrap_or_else(|| "—".to_owned());

            let mut port_card = card(p).p(px(14.)).gap(px(10.)).child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(9.))
                            .min_w_0()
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
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if pt.connected { p.ink } else { p.ink_muted })
                                    .truncate()
                                    .child(pt.name(en).to_owned()),
                            ),
                    )
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(6.))
                            .child(tag_pill(
                                p,
                                temp_tone,
                                format!("{} {temperature}", t("热态", "Die")),
                            ))
                            .child(status_pill(
                                p,
                                if pt.charging {
                                    Tone::Ok
                                } else if pt.connected {
                                    Tone::Info
                                } else {
                                    Tone::Neutral
                                },
                                pt.status(en),
                                pt.charging,
                            )),
                    ),
            );

            port_card = port_card.child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(metric_tile(
                        p,
                        t("实测输出", "Measured"),
                        format!("{} W", device::power(pt.watts())),
                        if pt.charging {
                            Some(p.port_color(i))
                        } else {
                            None
                        },
                    ))
                    .child(metric_tile(
                        p,
                        t("快充协议", "Protocol"),
                        pt.fc_protocol.as_deref().unwrap_or("—").to_owned(),
                        None,
                    ))
                    .child(metric_tile(
                        p,
                        t("当前预算 / 上限", "Budget / Max"),
                        format!("{budget_str} / {} W", spec.power),
                        None,
                    ))
                    .child(metric_tile(p, t("输入总线", "Bus Vin"), vin_str, None)),
            );

            if temperature == "warm" {
                port_card = port_card.child(banner(
                    p,
                    Tone::Warn,
                    IconName::Thermometer,
                    t(
                        "温度档升高，留意后续变化",
                        "Warm die reading — monitor thermal trend",
                    ),
                    None,
                ));
            }

            if pt.connected {
                let pd = s.pd.as_ref().and_then(|m| m.get(&pt.port));
                let fields = pd
                    .map(|v| diagnostics::pd_report(v, en))
                    .unwrap_or_default();

                let mut chips = div().h_flex().flex_wrap().gap(px(6.));
                let mut warnings = Vec::new();
                if fields.is_empty() {
                    chips = chips.child(hint(
                        p,
                        if s.pd.is_none() {
                            t("PD 信息不可用", "PD data unavailable")
                        } else {
                            t("无可用 PD 协商明细", "No PD negotiation details reported")
                        },
                    ));
                } else {
                    for f_item in fields {
                        let is_warn = f_item.contains("不支持")
                            || f_item.contains("不匹配")
                            || f_item.contains("mismatch")
                            || f_item.contains("unsupported")
                            || f_item.contains("no EPR");
                        if is_warn {
                            warnings.push(f_item);
                        } else {
                            chips = chips.child(tag_pill(p, Tone::Neutral, f_item));
                        }
                    }
                }
                port_card = port_card.child(chips);
                for w in warnings {
                    port_card = port_card.child(banner(p, Tone::Warn, IconName::Cable, w, None));
                }
                if !pt.charging {
                    port_card = port_card.child(hint(
                        p,
                        t(
                            "未充电不能单独判定满电或关口。",
                            "Idle does not prove full battery or disabled port.",
                        ),
                    ));
                }
            }

            content = content.child(port_card);
        }

        content.child(banner(
            p,
            Tone::Neutral,
            IconName::Info,
            t(
                "仅展示设备真实上报字段；实际功率低于上限不能单独证明线材限速。",
                "Only device-reported fields are shown. Lower draw alone does not prove a cable bottleneck.",
            ),
            None,
        ))
    }

    pub(super) fn events(&self, p: &Palette, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        let t = |z, e| tr(en, z, e);
        let label = if l.prefs.notifications {
            t("系统通知已开启", "Notifications on")
        } else {
            t("开启系统通知", "Enable notifications")
        };
        let notify = btn(cx, "notify", label, |this, _, cx| {
            this.prefs(cx, |d| {
                d.live.prefs.notifications = !d.live.prefs.notifications
            });
        })
        .icon(IconName::Bell)
        .selected(l.prefs.notifications);

        let quiet = btn(
            cx,
            "quiet",
            t("夜间免打扰 23–07", "Quiet hours 23–07"),
            |this, _, cx| {
                this.prefs(cx, |d| {
                    d.live.prefs.quiet_nights = !d.live.prefs.quiet_nights
                });
            },
        )
        .icon(IconName::Moon)
        .selected(l.prefs.quiet_nights);

        let recent = btn(
            cx,
            "events-refresh",
            t("最近 24 小时", "Last 24 hours"),
            |this, _, cx| this.send(cx, Request::Report(now() - 86400, now() + 1)),
        )
        .icon(IconName::RotateCw)
        .disabled(l.facts.is_none());

        let description = t(
            "记录插拔、充电变化、协议、温度、连接与操作结果。充电后持续低于 1 W 达 5 分钟会提醒，同类通知 30 分钟冷却。",
            "Tracks connections, charging, protocol, thermal, and command events. Alerts after 5 min below 1 W; 30 min dedup cooldown.",
        );

        let controls_card = card(p)
            .p(px(16.))
            .gap(px(10.))
            .child(section_header(
                p,
                IconName::Bell,
                t("通知策略", "Notification preferences"),
                Some(description.into()),
            ))
            .child(row().child(notify).child(quiet).child(recent));

        let mut content = stack().child(controls_card);

        if let Some(r) = &l.report {
            let mut feed_card = card(p).overflow_hidden().child(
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
                        IconName::Activity,
                        t("事件时间线", "Event timeline"),
                        None,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_features(tnum())
                            .text_color(p.ink_muted)
                            .child(format!("{} – {}", stamp(r.from), stamp(r.until))),
                    ),
            );

            if r.events.is_empty() {
                feed_card = feed_card.child(
                    div()
                        .p(px(24.))
                        .v_flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            Icon::new(IconName::CircleCheck)
                                .size(px(18.))
                                .text_color(p.ink_muted),
                        )
                        .child(hint(p, t("此时段暂无记录事件", "No events in this period"))),
                );
            } else {
                for (idx, (time, msg)) in r.events.iter().enumerate() {
                    let (dot_fg, _, _) = p.tone_colors(event_tone(msg));
                    feed_card = feed_card.child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(16.))
                            .py(px(9.))
                            .when(idx > 0, |this| this.border_t_1().border_color(p.divider))
                            .child(div().w(px(7.)).h(px(7.)).rounded(px(999.)).bg(dot_fg))
                            .child(
                                div()
                                    .w(px(122.))
                                    .flex_shrink_0()
                                    .text_xs()
                                    .font_features(tnum())
                                    .text_color(p.ink_muted)
                                    .child(stamp(*time)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(p.ink)
                                    .child(msg.clone()),
                            ),
                    );
                }
            }
            content = content.child(feed_card);
        }
        content
    }

    pub(super) fn history(
        &self,
        p: &Palette,
        f: &Facts,
        l: &Monitor,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let t = |z, e| tr(en, z, e);
        let showing_recording = l
            .report
            .as_ref()
            .is_some_and(|r| l.last_recording == Some((r.from, r.until)));

        let mut periods = row();
        for (i, (dur, zh, english)) in [
            (3600, "1 小时", "1 hour"),
            (86400, "24 小时", "24 hours"),
            (604800, "7 天", "7 days"),
            (2592000, "30 天", "30 days"),
        ]
        .into_iter()
        .enumerate()
        {
            periods = periods.child(
                btn(cx, ("period", i), t(zh, english), move |this, _, cx| {
                    this.period = dur;
                    this.offset = 0;
                    this.load_period(cx)
                })
                .selected(!showing_recording && self.period == dur && self.offset == 0),
            );
        }

        let nav_controls = row()
            .child(
                btn(cx, "earlier", t("上一段", "Previous"), |this, _, cx| {
                    this.offset += 1;
                    this.load_period(cx)
                })
                .icon(IconName::ArrowLeft),
            )
            .child(
                btn(cx, "later", t("下一段", "Next"), |this, _, cx| {
                    this.offset -= 1;
                    this.load_period(cx)
                })
                .icon(IconName::ArrowRight)
                .disabled(self.offset == 0),
            )
            .child(
                btn(cx, "reload", t("更新", "Reload"), |this, _, cx| {
                    this.load_period(cx)
                })
                .icon(IconName::RotateCw),
            );

        let recording_bar = if let Some((start, end)) = l.recording {
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .pt(px(10.))
                .border_t_1()
                .border_color(p.divider)
                .child(
                    div()
                        .h_flex()
                        .items_center()
                        .gap(px(8.))
                        .child(status_pill(p, Tone::Danger, t("录制中", "Recording"), true))
                        .child(
                            div()
                                .text_xs()
                                .font_features(tnum())
                                .text_color(p.ink_secondary)
                                .child(format!("{} – {} · 30 s", stamp(start), stamp(end))),
                        ),
                )
                .child(
                    btn(
                        cx,
                        "stop",
                        t("结束录制", "Stop recording"),
                        |this, _, cx| {
                            this.desktop.update(cx, |d, cx| {
                                d.live.stop_recording(now() + 1);
                                cx.notify();
                            });
                        },
                    )
                    .icon(IconName::Square),
                )
        } else {
            let mut rec = row().child(hint(p, t("标记录制 · 每 30 秒", "Record · every 30s")));
            for (i, min) in [10, 30, 60].into_iter().enumerate() {
                rec = rec.child(
                    btn(
                        cx,
                        ("record", i),
                        format!("{min} min"),
                        move |this, _, cx| {
                            let start = now();
                            this.desktop.update(cx, |d, cx| {
                                d.live.recording = Some((start, start + min * 60));
                                d.refresh(cx);
                            })
                        },
                    )
                    .disabled(!l.online() || l.pending > 0),
                );
            }
            if let Some((start, end)) = l.last_recording {
                rec = rec.child(
                    btn(
                        cx,
                        "last-recording",
                        t("上次录制", "Last recording"),
                        move |this, _, cx| {
                            this.send(cx, Request::Report(start, end));
                        },
                    )
                    .selected(showing_recording),
                );
            }
            div()
                .pt(px(10.))
                .border_t_1()
                .border_color(p.divider)
                .child(rec)
        };

        let toolbar_card = card(p)
            .p(px(14.))
            .gap(px(10.))
            .child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(periods)
                    .child(nav_controls),
            )
            .child(recording_bar);

        let mut content = stack().child(toolbar_card);

        // Before & After Operation Comparison Card
        if let Some((before, due, after)) = &l.comparison {
            let mut cmp_card = card(p).p(px(16.)).gap(px(10.));
            if let Some(after) = after {
                let delta = after.total() - before.total();
                cmp_card = cmp_card.child(
                    div()
                        .h_flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(section_header(
                            p,
                            IconName::Activity,
                            t("操作前后实测对比", "Before & after comparison"),
                            Some(format!("{} → {}", stamp(before.time), stamp(after.time)).into()),
                        ))
                        .child(tag_pill(
                            p,
                            if delta.abs() < 0.05 {
                                Tone::Neutral
                            } else if delta > 0. {
                                Tone::Ok
                            } else {
                                Tone::Brand
                            },
                            format!("Δ {delta:+.2} W"),
                        )),
                );
                for (i, ((bp, aq), spec)) in before
                    .ports
                    .iter()
                    .zip(&after.ports)
                    .zip(&f.ports)
                    .enumerate()
                {
                    let dp = aq.watts() - bp.watts();
                    cmp_card = cmp_card.child(
                        div()
                            .h_flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .py(px(6.))
                            .border_t_1()
                            .border_color(p.divider)
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(port_badge(
                                        p,
                                        i,
                                        spec.name.clone(),
                                        aq.charging,
                                        aq.connected,
                                    ))
                                    .child(div().text_xs().text_color(p.ink_secondary).child(
                                        format!(
                                            "{} → {}",
                                            bp.fc_protocol.as_deref().unwrap_or("—"),
                                            aq.fc_protocol.as_deref().unwrap_or("—")
                                        ),
                                    ))
                                    .when(!bp.same_load(aq), |this| {
                                        this.child(tag_pill(
                                            p,
                                            Tone::Warn,
                                            t("负载变更", "Load changed"),
                                        ))
                                    }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .font_features(tnum())
                                    .text_color(p.ink)
                                    .child(format!(
                                        "{:.2} → {:.2} W ({dp:+.2})",
                                        bp.watts(),
                                        aq.watts()
                                    )),
                            ),
                    );
                }
            } else {
                cmp_card = cmp_card
                    .child(section_header(
                        p,
                        IconName::Clock,
                        t("操作前后对比", "Before & after comparison"),
                        None,
                    ))
                    .child(hint(
                        p,
                        format!(
                            "{} {}",
                            t("等待下一次有效读数，最早", "Awaiting next reading after"),
                            stamp(*due)
                        ),
                    ));
            }
            content = content.child(cmp_card);
        }

        // Main Report Chart + Per-Port Energy Breakdown
        if let Some(r) = &l.report {
            let (from, until) = (r.from, r.until);
            let mut chart_card = card(p).p(px(16.)).gap(px(12.)).child(
                div()
                    .h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(section_header(
                        p,
                        IconName::ChartLine,
                        t("本机采样曲线与电量汇总", "Local power curve & energy"),
                        Some(format!("{} – {}", stamp(from), stamp(until - 1)).into()),
                    ))
                    .when(!r.rows.is_empty(), |this| {
                        this.child(
                            row()
                                .child(
                                    btn(cx, "csv", t("导出 CSV", "CSV"), move |this, _, cx| {
                                        this.send(cx, Request::Export(from, until, false))
                                    })
                                    .icon(IconName::Download),
                                )
                                .child(
                                    btn(
                                        cx,
                                        "json",
                                        t("导出 JSON", "JSON"),
                                        move |this, _, cx| {
                                            this.send(cx, Request::Export(from, until, true))
                                        },
                                    )
                                    .icon(IconName::Download),
                                ),
                        )
                    }),
            );

            if r.rows.is_empty() {
                chart_card = chart_card.child(well(p).p(px(20.)).items_center().child(hint(
                    p,
                    t("该时段暂无本机采样记录", "No local readings in this period"),
                )));
            } else {
                let mut lines = vec![];
                let mut legend = row();
                let mut wh = 0.;
                for stats in &r.rows {
                    let i = stats.port - 1;
                    let Some(spec) = f.ports.get(i) else { continue };
                    let shade = color(i, p);
                    legend = legend.child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(5.))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(999.))
                            .bg(p.port_soft(i))
                            .border_1()
                            .border_color(p.port_border(i))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .font_features(tnum())
                            .text_color(shade)
                            .child(div().w(px(6.)).h(px(6.)).rounded(px(999.)).bg(shade))
                            .child(format!("{} · {:.2} Wh", spec.name, stats.wh)),
                    );
                    lines.push((stats.points.clone(), shade));
                    wh += stats.wh;
                }

                let mut kpi_strip = div().h_flex().flex_wrap().gap(px(10.)).child(metric_tile(
                    p,
                    t("总输出电量", "Total output energy"),
                    format!("{wh:.3} Wh"),
                    Some(p.brand),
                ));
                if l.prefs.price > 0. {
                    kpi_strip = kpi_strip.child(metric_tile(
                        p,
                        t("输出侧估算费用", "Output-side estimate"),
                        format!("{:.4}", l.prefs.price * wh / 1000.),
                        None,
                    ));
                }

                chart_card = chart_card
                    .child(kpi_strip)
                    .child(legend)
                    .child(plot(p, lines, from, until, 152.))
                    .child(hint(
                        p,
                        t(
                            "按时间分桶显示均值，断采自动分段。峰值取原始读数，电量按相邻有效样本积分估算。",
                            "Time-bucket means, broken cleanly at gaps. Raw peaks and trapezoidal integrated output energy.",
                        ),
                    ));

                let mut breakdown = well(p).v_flex().px(px(12.)).py(px(4.));
                for (idx, st) in r.rows.iter().enumerate() {
                    let Some(spec) = f.ports.get(st.port - 1) else {
                        continue;
                    };
                    let share = if wh > 0. { st.wh * 100. / wh } else { 0. };
                    let previous = r
                        .previous
                        .iter()
                        .find(|pr| pr.port == st.port)
                        .map(|pr| format!("{:.3} Wh / {} s", pr.wh, pr.measured))
                        .unwrap_or_else(|| "—".to_owned());

                    breakdown = breakdown.child(
                        div()
                            .v_flex()
                            .gap(px(4.))
                            .py(px(9.))
                            .when(idx > 0, |this| this.border_t_1().border_color(p.divider))
                            .child(
                                div()
                                    .h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .h_flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .child(port_badge(
                                                p,
                                                st.port - 1,
                                                spec.name.clone(),
                                                st.wh > 0.,
                                                st.measured > 0,
                                            ))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_features(tnum())
                                                    .text_color(p.ink)
                                                    .child(format!(
                                                        "{} {:.2} W · {} {:.2} W",
                                                        t("峰值", "Peak"),
                                                        st.peak,
                                                        t("均值", "Mean"),
                                                        st.mean
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .font_features(tnum())
                                            .text_color(p.ink)
                                            .child(format!("{:.3} Wh · {share:.1}%", st.wh)),
                                    ),
                            )
                            .child(
                                div()
                                    .pl(px(42.))
                                    .text_xs()
                                    .font_features(tnum())
                                    .text_color(p.ink_muted)
                                    .child(format!(
                                        "{} {} · {} {} · {} {} s · {} {previous}",
                                        t("会话", "Sessions"),
                                        st.sessions,
                                        t("充电", "Active"),
                                        duration(st.active),
                                        t("采样覆盖", "Covered"),
                                        st.measured,
                                        t("上一时段", "Prev")
                                    )),
                            ),
                    );
                }
                chart_card = chart_card.child(breakdown);
            }
            content = content.child(chart_card);
        }

        // Device Built-in Sample Memory Card
        let mut memory_btns = row();
        for pt in &f.ports {
            let id = pt.index;
            memory_btns = memory_btns.child(
                btn(cx, ("memory", id), pt.name.clone(), move |this, _, cx| {
                    this.desktop.update(cx, |d, _| d.live.memory = None);
                    this.send(cx, Request::Memory(id));
                })
                .disabled(!l.online() || l.pending != 0)
                .selected(l.memory.as_ref().is_some_and(|(n, _)| *n == id)),
            );
        }

        let mut memory_card = card(p)
            .p(px(16.))
            .gap(px(10.))
            .child(section_header(
                p,
                IconName::Cpu,
                t("设备机身缓存样本", "On-device sample memory"),
                Some(
                    t(
                        "按样本序号展示（设备接口不附带时间戳）",
                        "Ordered by sample index (hardware buffer omits timestamps)",
                    )
                    .into(),
                ),
            ))
            .child(memory_btns);

        if let Some((port, readings)) = &l.memory {
            let n = readings.len();
            let points = readings
                .iter()
                .enumerate()
                .map(|(i, pt)| ReadingPoint {
                    at: i as i64,
                    watts: pt.watts(),
                    segment: 0,
                })
                .collect::<Vec<_>>();
            let mean = points.iter().map(|pt| pt.watts).sum::<f64>() / n.max(1) as f64;
            memory_card = memory_card.child(hint(
                p,
                format!(
                    "{n} {} · {} {:.4} W",
                    t("条样本，时间间隔未知", "samples, interval unknown"),
                    t("平均", "Mean"),
                    mean
                ),
            ));
            if n > 0 {
                memory_card = memory_card.child(plot(
                    p,
                    vec![(points, color(port - 1, p))],
                    0,
                    n as i64 - 1,
                    88.,
                ));
            }
        }
        content = content.child(memory_card);

        // Recent Session Segments Card
        if let Some(r) = &l.report
            && !r.sessions.is_empty()
        {
            let mut sess_card = card(p).p(px(16.)).gap(px(6.)).child(
                div().pb(px(4.)).child(section_header(
                    p,
                    IconName::Clock,
                    t("最近会话片段", "Recent session segments"),
                    Some(
                        t(
                            "各端口单次充电的峰值与输出电量",
                            "Peak draw and energy per charging session",
                        )
                        .into(),
                    ),
                )),
            );
            for &(id, start, end, peak, wh) in &r.sessions {
                if let Some(spec) = f.ports.get(id - 1) {
                    sess_card = sess_card.child(line(
                        p,
                        format!(
                            "{} · {} · {}",
                            spec.name,
                            stamp(start),
                            duration(end - start)
                        ),
                        format!("{peak:.2} W · {wh:.3} Wh"),
                    ));
                }
            }
            content = content.child(sess_card);
        }

        content
    }
}
