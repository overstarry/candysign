use crate::{Desktop, Reading, console::stamp, device::power};
use gpui_kit::{
    component::{ActiveTheme, Sizable, StyledExt, button::Button, scroll::ScrollableElement},
    *,
};

struct Widget {
    desktop: Entity<Desktop>,
    _subscription: Subscription,
}
impl Desktop {
    pub fn show_widget(desktop: &Entity<Desktop>, cx: &mut App) {
        if desktop.read(cx).widget_opening {
            return;
        }
        if let Some(h) = desktop.read(cx).widget
            && cx.windows().contains(&h)
        {
            cx.defer(move |cx| {
                let _ = h.update(cx, |_, window, _| window.activate_window());
            });
            return;
        }
        let d = desktop.clone();
        let pending = gpui_kit::open_window(
            WindowOptions {
                kind: WindowKind::Floating,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(304.), px(276.)),
                    cx,
                ))),
                window_min_size: Some(size(px(255.), px(160.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("CandySign".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            move |_, cx| {
                cx.new(|cx| Widget {
                    _subscription: cx.observe(&d, |_, _, cx| cx.notify()),
                    desktop: d,
                })
            },
        );
        desktop.update(cx, |d, _| d.widget_opening = true);
        let state = desktop.clone();
        cx.spawn(async move |cx| {
            let result = pending.await;
            state.update(cx, |d, cx| {
                d.widget_opening = false;
                match result {
                    Ok((handle, _)) => d.widget = Some(handle),
                    Err(_) => d.live.note = "组件打开失败 / Widget unavailable".into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
impl Render for Widget {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self.desktop.read(cx);
        let m = &d.live;
        let fresh = d.status == Reading::Current && (d.demo || m.online());
        let total = if fresh {
            format!("{} W", power(d.total_watts()))
        } else {
            "— W".into()
        };
        let label = if d.demo {
            d.text("演示", "Demo")
        } else {
            d.connection_status()
        };
        let mut body = div()
            .v_flex()
            .gap_1()
            .text_sm()
            .id("widget-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar();
        if d.demo && fresh {
            for (i, name) in ["A", "C1", "C2", "C3", "C4"].into_iter().enumerate() {
                body = body.child(
                    div()
                        .h_flex()
                        .justify_between()
                        .child(name)
                        .child(format!("{} W", power(d.watts(i)))),
                );
            }
        }
        if let Some(f) = &m.facts
            && let Some(s) = &m.snapshot
        {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{} · {}", f.product_family, stamp(s.time))),
            );
            if fresh {
                for (i, p) in s.ports.iter().enumerate() {
                    body = body.child(
                        div()
                            .h_flex()
                            .justify_between()
                            .child(m.port_name(f, i))
                            .child(format!("{} W", power(p.watts()))),
                    );
                }
            }
        }
        div()
            .size_full()
            .v_flex()
            .gap_2()
            .p_3()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(total),
                    )
                    .child(div().text_sm().child(label)),
            )
            .child(body)
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .child(
                        Button::new("widget-refresh")
                            .small()
                            .label(d.text("刷新", "Refresh"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.desktop.update(cx, |d, cx| d.refresh(cx))
                            })),
                    )
                    .child(
                        Button::new("widget-console")
                            .small()
                            .label(d.text("控制中心", "Control center"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let _ = Desktop::show_settings(&this.desktop, cx);
                            })),
                    ),
            )
    }
}
