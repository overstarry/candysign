use super::*;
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
    pub(super) fn extensions(&self, l: &Monitor, en: bool, cx: &Context<Self>) -> Div {
        let t = |z, e| tr(en, z, e);
        let f = &self.extensions;
        let feed = &l.feed;
        let mut http = row().child(
            div()
                .w(px(186.))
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
        let mut body=stack()
          .child(heading(t("独立遥测","Independent telemetry")))
          .child(hint(cx,t("只读预览，不参与供电控制和历史统计。地址与凭据仅用于本次连接。","Read-only preview, separate from control and history. Credentials are used for this connection only.")))
          .child(heading(t("局域网 IPv4 · 每 3 秒","LAN IPv4 · every 3s"))).child(http)
          .child(heading(t("MQTT v5 · 电量与配额","MQTT v5 · history and allocation")))
          .child(hint(cx,t("填写 mqtts://主机:端口/设备序列号，用户名与密码可选。明文 mqtt:// 只允许匿名私网。需要 Broker 已有遥测流。","Use mqtts://host:port/PSN with optional credentials. Plain MQTT requires anonymous private IPv4. Requires an existing stream.")))
          .child(Input::new(&f.broker).id("broker").small())
          .child(row().child(div().w(px(152.)).child(Input::new(&f.user).id("mqtt-user").small()))
                .child(div().w(px(152.)).child(Input::new(&f.password).id("mqtt-secret").small())).child(mqtt));
        if feed.running() {
            body = body.child(
                row()
                    .child(btn(
                        cx,
                        "stop-feed",
                        t("停止采集", "Stop"),
                        |this, _, cx| {
                            this.desktop.update(cx, |d, cx| {
                                d.live.feed.stop();
                                cx.notify();
                            })
                        },
                    ))
                    .child(hint(
                        cx,
                        if feed.data.is_some() {
                            t("采集中", "Running")
                        } else {
                            t("正在验证数据源…", "Verifying data…")
                        },
                    )),
            );
        }
        if !feed.error.is_empty() {
            body = body.child(heading(feed.error.clone()));
        }
        if let Some(data) = &feed.data {
            body = body.child(heading(format!(
                "{} · {} · {}",
                data.source,
                stamp(data.at),
                t("最近接收", "Last received")
            )));
            for (n, mv, ma) in &data.ports {
                body = body.child(line(
                    cx,
                    format!("ID {n} · {:.3} V × {:.3} A", mv / 1000., ma / 1000.),
                    format!("{} W", device::power(mv * ma / 1e6)),
                ));
            }
            if let Some((total, left)) = data.budget {
                body = body.child(line(
                    cx,
                    t("预算 / 剩余", "Budget / remaining"),
                    format!("{total} / {left} W"),
                ));
                for (i, (cap, usage)) in data.caps.iter().enumerate() {
                    body = body.child(line(
                        cx,
                        format!("ID {i} · {}", t("配额 / 使用", "Cap / usage")),
                        format!("{cap} / {usage} W"),
                    ));
                }
            }
        }
        body=body.child(heading(t("桌面组件与系统快捷指令","Widget and system shortcuts")))
            .child(row().child(btn(cx,"widget",t("打开悬浮组件","Open widget"),|this,_,cx|Desktop::show_widget(&this.desktop,cx))))
            .child(hint(cx,t("在快捷指令的“运行 Shell 脚本”中粘贴命令。只读本机最后一份采样，超过 75 秒不返回单独瓦数。","Paste into Run Shell Script. Reads the last local sample. Power-only output expires after 75 seconds.")));
        #[cfg(unix)]
        if let Ok(path) = std::env::current_exe() {
            let mut copies = row();
            for (i, (arg, label)) in [
                ("--power", t("复制功率命令", "Copy watts command")),
                ("--status-json", t("复制 JSON 命令", "Copy JSON command")),
            ]
            .into_iter()
            .enumerate()
            {
                let cmd = format!(
                    "'{}' {arg}",
                    path.to_string_lossy().replace('\'', "'\"'\"'")
                );
                copies = copies.child(btn(cx, ("shortcut", i), label, move |this, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(cmd.clone()));
                    this.note(cx, "已复制 / Copied");
                }));
            }
            body = body.child(copies);
        }
        body.child(hint(cx, "--power  ·  --status-json  ·  --widget"))
    }
}
