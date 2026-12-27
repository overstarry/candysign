use super::*;
use crate::design::well;
use crate::integrations::Source;
use zeroize::Zeroizing;

pub(super) struct Fields {
    ip: Entity<InputState>,
    broker: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
}

impl Fields {
    pub fn new(win: &mut Window, cx: &mut Context<Console>) -> Self {
        let mut field = |placeholder: &'static str, secret| {
            cx.new(|cx| {
                InputState::new(win, cx)
                    .placeholder(placeholder)
                    .masked(secret)
            })
        };
        Self {
            ip: field("192.168.1.10", false),
            broker: field("mqtts://broker:8883/PSN", true),
            user: field("Username", true),
            password: field("Password", true),
        }
    }
}

impl Console {
    pub(super) fn extensions(&self, p: &Palette, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        let t = |z, e| tr(en, z, e);
        let f = &self.extensions;
        let feed = &l.feed;

        let mut http = row().child(
            div()
                .w(px(196.))
                .child(Input::new(&f.ip).id("lan-ip").small()),
        );
        for (i, json) in [true, false].into_iter().enumerate() {
            http = http.child(
                btn(
                    cx,
                    ("source", i),
                    if json { "JSON" } else { "Prometheus" },
                    move |this, _, cx| {
                        let address = this.extensions.ip.read(cx).value().trim().to_owned();
                        this.desktop.update(cx, |d, cx| {
                            d.live.feed.start(Source::Http(address, json));
                            cx.notify();
                        });
                    },
                )
                .disabled(feed.running()),
            );
        }

        let mqtt = btn(
            cx,
            "subscribe",
            t("仅订阅遥测", "Subscribe only"),
            |this, win, cx| {
                let f = &this.extensions;
                let source = Source::Mqtt {
                    address: f.broker.read(cx).value().trim().to_owned(),
                    user: Zeroizing::new(f.user.read(cx).value().to_string()),
                    password: Zeroizing::new(f.password.read(cx).value().to_string()),
                };
                this.extensions = Fields::new(win, cx);
                this.desktop.update(cx, |d, cx| {
                    d.live.feed.start(source);
                    cx.notify();
                });
            },
        )
        .disabled(feed.running());

        let mut telemetry_card = card(p)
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
                        IconName::Radio,
                        t("独立只读遥测", "Independent read-only telemetry"),
                        Some(
                            t(
                                "仅做实时只读预览，不参与供电控制与本机历史统计；地址与凭据仅用于本次连接。",
                                "Read-only preview, isolated from controls and local history. Credentials live in memory only.",
                            )
                            .into(),
                        ),
                    ))
                    .child(status_pill(
                        p,
                        if feed.running() {
                            if feed.data.is_some() {
                                Tone::Ok
                            } else {
                                Tone::Warn
                            }
                        } else {
                            Tone::Neutral
                        },
                        if feed.running() {
                            if feed.data.is_some() {
                                t("采集中", "Streaming")
                            } else {
                                t("验证中", "Verifying")
                            }
                        } else {
                            t("未运行", "Idle")
                        },
                        feed.running(),
                    )),
            )
            .child(
                well(p)
                    .v_flex()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(heading(p, t("局域网 IPv4 · 每 3 秒轮询", "LAN IPv4 · every 3s")))
                    .child(http),
            )
            .child(
                well(p)
                    .v_flex()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(heading(
                        p,
                        t("MQTT v5 · 电量与配额订阅", "MQTT v5 · telemetry & budget"),
                    ))
                    .child(hint(
                        p,
                        t(
                            "填写 mqtts://主机:端口/设备序列号，用户名密码可选。明文 mqtt:// 仅允许匿名私网。",
                            "Use mqtts://host:port/PSN (optional auth). Plain mqtt:// requires anonymous private IPv4.",
                        ),
                    ))
                    .child(Input::new(&f.broker).id("broker").small())
                    .child(
                        row()
                            .child(div().w(px(160.)).child(Input::new(&f.user).id("mqtt-user").small()))
                            .child(
                                div()
                                    .w(px(160.))
                                    .child(Input::new(&f.password).id("mqtt-secret").small()),
                            )
                            .child(mqtt),
                    ),
            );

        if feed.running() {
            telemetry_card = telemetry_card.child(
                row()
                    .child(
                        btn(
                            cx,
                            "stop-feed",
                            t("停止采集", "Stop stream"),
                            |this, _, cx| {
                                this.desktop.update(cx, |d, cx| {
                                    d.live.feed.stop();
                                    cx.notify();
                                })
                            },
                        )
                        .icon(IconName::Square),
                    )
                    .child(hint(
                        p,
                        if feed.data.is_some() {
                            t("正在接收只读遥测流", "Receiving read-only stream")
                        } else {
                            t("正在验证数据源…", "Verifying data source…")
                        },
                    )),
            );
        }

        if !feed.error.is_empty() {
            telemetry_card = telemetry_card.child(banner(
                p,
                Tone::Danger,
                IconName::CircleAlert,
                feed.error.clone(),
                None,
            ));
        }

        if let Some(data) = &feed.data {
            let mut feed_box = well(p).v_flex().p(px(12.)).gap(px(4.)).child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .pb(px(4.))
                    .child(heading(
                        p,
                        format!("{} · {}", data.source, t("实时帧", "Live frame")),
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_features(tnum())
                            .text_color(p.ink_muted)
                            .child(stamp(data.at)),
                    ),
            );
            for (n, mv, ma) in &data.ports {
                feed_box = feed_box.child(line(
                    p,
                    format!("ID {n} · {:.3} V × {:.3} A", mv / 1000., ma / 1000.),
                    format!("{} W", device::power(mv * ma / 1e6)),
                ));
            }
            if let Some((total, left)) = data.budget {
                feed_box = feed_box.child(line(
                    p,
                    t("预算 / 剩余", "Budget / remaining"),
                    format!("{total} / {left} W"),
                ));
                for (i, (cap, usage)) in data.caps.iter().enumerate() {
                    feed_box = feed_box.child(line(
                        p,
                        format!("ID {i} · {}", t("配额 / 使用", "Cap / usage")),
                        format!("{cap} / {usage} W"),
                    ));
                }
            }
            telemetry_card = telemetry_card.child(feed_box);
        }

        // Widget & Shortcuts Card
        let mut shortcuts_card = card(p)
            .p(px(16.))
            .gap(px(12.))
            .child(section_header(
                p,
                IconName::PictureInPicture2,
                t("桌面悬浮组件与系统快捷指令", "Floating HUD & system shortcuts"),
                Some(
                    t(
                        "在系统快捷指令中粘贴命令。只读本机最后一份采样，超过 75 秒不返回单独瓦数。",
                        "Paste into a system shortcut. Reads last local sample; power-only output expires after 75s.",
                    )
                    .into(),
                ),
            ))
            .child(
                row().child(
                    btn(
                        cx,
                        "widget",
                        t("打开悬浮组件", "Open floating widget"),
                        |this, _, cx| Desktop::show_widget(&this.desktop, cx),
                    )
                    .primary()
                    .icon(IconName::PictureInPicture2),
                ),
            );

        if let Ok(path) = std::env::current_exe() {
            let mut copies = row();
            for (i, (arg, label)) in [
                ("--power", t("复制功率命令", "Copy watts command")),
                ("--status-json", t("复制 JSON 命令", "Copy JSON command")),
            ]
            .into_iter()
            .enumerate()
            {
                let path = path.to_string_lossy();
                #[cfg(unix)]
                let cmd = format!("'{}' {arg}", path.replace('\'', "'\"'\"'"));
                #[cfg(windows)]
                let cmd = format!("& \"{path}\" {arg}");
                copies = copies.child(
                    btn(cx, ("shortcut", i), label, move |this, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(cmd.clone()));
                        this.note(cx, "已复制 / Copied");
                    })
                    .icon(IconName::Copy),
                );
            }
            shortcuts_card = shortcuts_card.child(copies);
        }

        shortcuts_card = shortcuts_card.child(
            div()
                .h_flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(
                    Icon::new(IconName::Terminal)
                        .size(px(13.))
                        .text_color(p.ink_muted),
                )
                .child(tag_pill(p, Tone::Neutral, "--power"))
                .child(tag_pill(p, Tone::Neutral, "--status-json"))
                .child(tag_pill(p, Tone::Neutral, "--widget")),
        );

        stack().child(telemetry_card).child(shortcuts_card)
    }
}
