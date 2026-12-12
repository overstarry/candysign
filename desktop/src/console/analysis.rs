use super::*;
use crate::device::tr;

fn duration(seconds: i64) -> String {
    format!(
        "{}h {:02}m {:02}s",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

impl Console {
    pub(super) fn diagnosis(
        &self,
        f: &Facts,
        l: &Monitor,
        s: &Sample,
        en: bool,
        cx: &Context<Self>,
    ) -> Div {
        let t = |z, e| tr(en, z, e);
        let mut content = stack()
            .child(line(
                cx,
                f.product_family.clone(),
                format!("{} W", f.max_power_budget),
            ))
            .child(line(
                cx,
                t("固件 / FPGA", "Firmware / FPGA"),
                format!(
                    "{} / {}",
                    l.info.app_version.as_deref().unwrap_or("—"),
                    l.info.fpga_version.as_deref().unwrap_or("—")
                ),
            ))
            .child(line(
                cx,
                format!(
                    "Wi-Fi · {} {}",
                    t("信道", "Channel"),
                    l.info.channel.map(|n| n.to_string()).unwrap_or_default()
                ),
                diagnostics::network(&l.info, en),
            ));
        for (spec, p) in f.ports.iter().zip(&s.ports) {
            content = content.child(heading(format!(
                "{} · {} · {}",
                spec.name,
                p.name(en),
                p.status(en)
            )));
            let temperature = p.die_temperature.as_deref().unwrap_or("—");
            let mut detail = vec![
                format!(
                    "{} W · {} · {}",
                    device::power(p.watts()),
                    p.fc_protocol.as_deref().unwrap_or("—"),
                    temperature
                ),
                format!(
                    "{} {} W · {} {} W",
                    t("额定上限", "Max"),
                    spec.power,
                    t("当前预算", "Budget"),
                    p.power_budget
                        .map(device::power)
                        .unwrap_or_else(|| "—".to_owned())
                ),
            ];
            if let Some(mv) = p.vin_mv {
                detail.push(format!("{} {:.3} V", t("输入", "Input"), mv / 1000.))
            }
            if temperature == "warm" {
                detail.push(t("温度档升高，留意后续变化", "Warm reading, monitor trend").into())
            }
            if p.connected {
                let pd = s.pd.as_ref().and_then(|m| m.get(&p.port));
                let fields = pd
                    .map(|v| diagnostics::pd_report(v, en))
                    .unwrap_or_default();
                if fields.is_empty() {
                    detail.push(
                        if s.pd.is_none() {
                            t("PD 信息不可用", "PD data unavailable")
                        } else {
                            t("无可用 PD 协商明细", "No PD negotiation details")
                        }
                        .into(),
                    );
                }
                detail.extend(fields);
                if !p.charging {
                    detail.push(
                        t(
                            "未充电不能判定满电或关口",
                            "Idle does not indicate full battery or disabled port",
                        )
                        .into(),
                    )
                }
            }
            content = content.child(hint(cx, detail.join("   ·   ")));
        }
        content.child(hint(cx,t("只有设备上报的字段才会显示。实际功率低于上限不能单独证明线材限速。","Only reported fields are shown. Low draw alone does not identify a cable bottleneck.")))
    }

    pub(super) fn events(&self, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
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
        .selected(l.prefs.quiet_nights);
        let recent = btn(
            cx,
            "events-refresh",
            t("最近 24 小时", "Last 24 hours"),
            |this, _, cx| this.send(cx, Request::Report(now() - 86400, now() + 1)),
        )
        .disabled(l.facts.is_none());
        let description = t(
            "记录插拔、充电变化、协议、温度、连接和操作结果。曾充电后持续低于 1 W 达 5 分钟会提醒，相同通知 30 分钟内只发送一次。",
            "Tracks connections, charging, protocol, temperature and command events. Alerts after 5 min below 1 W following charging. Duplicate alerts muted for 30 min.",
        );
        let mut content = stack()
            .child(row().child(notify).child(quiet).child(recent))
            .child(hint(cx, description));
        if let Some(r) = &l.report {
            content = content.child(heading(format!("{} – {}", stamp(r.from), stamp(r.until))));
            for (time, msg) in &r.events {
                content = content.child(line(cx, stamp(*time), msg.clone()));
            }
            if r.events.is_empty() {
                content = content.child(hint(cx, t("此时段暂无事件", "No events in this period")));
            }
        }
        content
    }

    pub(super) fn history(&self, f: &Facts, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        let t = |z, e| tr(en, z, e);
        let mut periods = row();
        let showing_recording = l
            .report
            .as_ref()
            .is_some_and(|r| l.last_recording == Some((r.from, r.until)));
        for (i, (duration, zh, english)) in [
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
                    this.period = duration;
                    this.offset = 0;
                    this.load_period(cx)
                })
                .selected(!showing_recording && self.period == duration && self.offset == 0),
            );
        }
        periods = periods
            .child(btn(
                cx,
                "earlier",
                t("上一段", "Previous"),
                |this, _, cx| {
                    this.offset += 1;
                    this.load_period(cx)
                },
            ))
            .child(
                btn(cx, "later", t("下一段", "Next"), |this, _, cx| {
                    this.offset -= 1;
                    this.load_period(cx)
                })
                .disabled(self.offset == 0),
            )
            .child(btn(cx, "reload", t("更新", "Reload"), |this, _, cx| {
                this.load_period(cx)
            }));
        let mut content = stack().child(periods);
        if let Some((start, end)) = l.recording {
            content = content.child(
                row()
                    .child(format!("{} – {} · 30 s", stamp(start), stamp(end)))
                    .child(btn(
                        cx,
                        "stop",
                        t("结束录制", "Stop recording"),
                        |this, _, cx| {
                            this.desktop.update(cx, |d, cx| {
                                d.live.stop_recording(now() + 1);
                                cx.notify();
                            });
                        },
                    )),
            );
        } else {
            let mut record = row().child(hint(cx, t("标记录制 · 每 30 秒", "Record · every 30s")));
            for (i, min) in [10, 30, 60].into_iter().enumerate() {
                record = record.child(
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
                )
            }
            if let Some((start, end)) = l.last_recording {
                record = record.child(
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
            content = content.child(record);
        }
        if let Some((before, due, after)) = &l.comparison {
            content = content.child(heading(t("操作前后对比", "Before and after")));
            if let Some(after) = after {
                content = content.child(hint(
                    cx,
                    format!(
                        "{} → {} · Δ {:+.2} W",
                        stamp(before.time),
                        stamp(after.time),
                        after.total() - before.total()
                    ),
                ));
                for ((p, q), spec) in before.ports.iter().zip(&after.ports).zip(&f.ports) {
                    content = content.child(line(
                        cx,
                        format!(
                            "{} · {} → {}",
                            spec.name,
                            p.fc_protocol.as_deref().unwrap_or("—"),
                            q.fc_protocol.as_deref().unwrap_or("—")
                        ),
                        format!(
                            "{:.2} → {:.2} W ({:+.2}) {}",
                            p.watts(),
                            q.watts(),
                            q.watts() - p.watts(),
                            if !p.same_load(q) {
                                t("负载变更", "Load changed")
                            } else {
                                ""
                            }
                        ),
                    ));
                }
            } else {
                content = content.child(hint(
                    cx,
                    format!(
                        "{} {}",
                        t("等待下一次读数，最早", "Awaiting reading after"),
                        stamp(*due)
                    ),
                ));
            }
        }
        if let Some(r) = &l.report {
            let (from, until) = (r.from, r.until);
            content = content.child(heading(format!("{} – {}", stamp(from), stamp(until - 1))));
            if r.rows.is_empty() {
                content = content.child(hint(
                    cx,
                    t("该时段暂无本机采样", "No local readings in this period"),
                ));
            } else {
                let mut lines = vec![];
                let mut legend = row();
                let mut wh = 0.;
                for stats in &r.rows {
                    let i = stats.port - 1;
                    let Some(spec) = f.ports.get(i) else { continue };
                    let shade = color(i, cx);
                    legend =
                        legend.child(div().text_color(shade).child(format!("● {}", spec.name)));
                    lines.push((stats.points.clone(), shade));
                    wh += stats.wh;
                }
                content=content.child(legend).child(plot(lines,from,until,142.))
                    .child(hint(cx,t("按时间分桶显示均值，断采分段。峰值取原始读数，电量按相邻有效样本估算。","Time-bucket means, separated at gaps. Raw peaks and integrated output energy.")));
                let cost = if l.prefs.price > 0. {
                    format!(
                        "  ·  {} {:.4}",
                        t("输出侧估算费用", "Output-side estimate"),
                        l.prefs.price * wh / 1000.
                    )
                } else {
                    String::new()
                };
                content = content.child(heading(format!(
                    "{} {wh:.3} Wh{cost}",
                    t("总输出电量", "Total output")
                )));
                for s in &r.rows {
                    let Some(spec) = f.ports.get(s.port - 1) else {
                        continue;
                    };
                    let previous = r
                        .previous
                        .iter()
                        .find(|p| p.port == s.port)
                        .map(|p| format!("{:.3} Wh / {} s", p.wh, p.measured))
                        .unwrap_or_else(|| "—".to_owned());
                    content = content.child(
                        div()
                            .v_flex()
                            .gap_1()
                            .child(line(
                                cx,
                                format!(
                                    "{}   {} {:.2} W  ·  {} {:.2} W",
                                    spec.name,
                                    t("峰值", "Peak"),
                                    s.peak,
                                    t("样本均值", "Mean"),
                                    s.mean
                                ),
                                format!(
                                    "{:.3} Wh  ·  {:.1}%",
                                    s.wh,
                                    if wh > 0. { s.wh * 100. / wh } else { 0. }
                                ),
                            ))
                            .child(hint(
                                cx,
                                format!(
                                    "{} {} · {} {} · {} {} s · {} {previous}",
                                    t("会话", "Sessions"),
                                    s.sessions,
                                    t("充电", "Active"),
                                    duration(s.active),
                                    t("有采样", "Covered"),
                                    s.measured,
                                    t("上一时段", "Previous")
                                ),
                            )),
                    );
                }
                content = content.child(
                    row()
                        .child(btn(
                            cx,
                            "csv",
                            t("导出 CSV", "Export CSV"),
                            move |this, _, cx| this.send(cx, Request::Export(from, until, false)),
                        ))
                        .child(btn(
                            cx,
                            "json",
                            t("导出 JSON", "Export JSON"),
                            move |this, _, cx| this.send(cx, Request::Export(from, until, true)),
                        )),
                );
            }
        }
        let mut memory = row().child(hint(
            cx,
            t("设备历史 · 按样本序号", "Device memory · sample index"),
        ));
        for p in &f.ports {
            let id = p.index;
            memory = memory.child(
                btn(cx, ("memory", id), p.name.clone(), move |this, _, cx| {
                    this.desktop.update(cx, |d, _| d.live.memory = None);
                    this.send(cx, Request::Memory(id));
                })
                .disabled(!l.online() || l.pending != 0)
                .selected(l.memory.as_ref().is_some_and(|(n, _)| *n == id)),
            );
        }
        content = content.child(memory);
        if let Some((port, readings)) = &l.memory {
            let n = readings.len();
            let points = readings
                .iter()
                .enumerate()
                .map(|(i, p)| ReadingPoint {
                    at: i as i64,
                    watts: p.watts(),
                    segment: 0,
                })
                .collect::<Vec<_>>();
            let mean = points.iter().map(|p| p.watts).sum::<f64>() / n.max(1) as f64;
            content = content.child(hint(
                cx,
                format!(
                    "{n} {} · {} {:.4} W",
                    t("样本，时间间隔未知", "samples, interval unknown"),
                    t("平均", "Mean"),
                    mean
                ),
            ));
            if n > 0 {
                content = content.child(plot(
                    vec![(points, color(port - 1, cx))],
                    0,
                    n as i64 - 1,
                    88.,
                ));
            }
        }
        if let Some(r) = &l.report
            && !r.sessions.is_empty()
        {
            content = content.child(heading(t(
                "最近会话片段 · 峰值与电量",
                "Recent session segments · peak and energy",
            )));
            for &(id, start, end, peak, wh) in &r.sessions {
                if let Some(spec) = f.ports.get(id - 1) {
                    content = content.child(line(
                        cx,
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
        }
        content
    }
}
