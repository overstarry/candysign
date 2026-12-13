use crate::design::{Palette, Tone, brand_mark, card, power_bus_bar, status_pill, tnum};
use crate::{Desktop, Reading, console::stamp, device::power};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Sizable, StyledExt,
    button::{Button, ButtonVariants},
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

struct Widget {
    desktop: Entity<Desktop>,
    _subscriptions: Vec<Subscription>,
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
                    size(px(320.), px(312.)),
                    cx,
                ))),
                window_min_size: Some(size(px(268.), px(180.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("CandySign".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                cx.new(|cx| Widget {
                    _subscriptions: vec![
                        cx.observe(&d, |_, _, cx| cx.notify()),
                        crate::ui::follow_system_appearance(&d, window, cx),
                    ],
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
        let p = Palette::of(cx);
        let d = self.desktop.read(cx);
        let m = &d.live;
        let fresh = d.status == Reading::Current && (d.demo || m.online());

        let (label, tone) = if d.demo {
            (d.text("演示", "Demo"), Tone::Brand)
        } else if fresh {
            (d.text("在线", "Live"), Tone::Ok)
        } else if !m.failure.is_empty() {
            (d.text("离线", "Offline"), Tone::Danger)
        } else {
            (d.connection_status(), Tone::Warn)
        };

        let budget = if d.demo {
            160
        } else {
            m.facts.as_ref().map_or(160, |f| f.max_power_budget)
        };

        let mut rows: Vec<(usize, String, f64, bool)> = Vec::new();
        if d.demo && fresh {
            for (i, name) in ["A", "C1", "C2", "C3", "C4"].into_iter().enumerate() {
                let w = d.watts(i);
                rows.push((i, name.to_owned(), w, w > 0.05));
            }
        } else if let Some(f) = &m.facts
            && let Some(s) = &m.snapshot
            && fresh
        {
            for (i, port) in s.ports.iter().enumerate() {
                rows.push((i, m.port_name(f, i), port.watts(), port.charging));
            }
        }

        let segments: Vec<(usize, f64)> = rows.iter().map(|(i, _, w, _)| (*i, *w)).collect();

        let mut list = card(&p).overflow_hidden();
        for (idx, (port_i, name, watts, active)) in rows.iter().enumerate() {
            let ch = p.port_color(*port_i);
            list = list.child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(6.))
                    .when(idx > 0, |this| this.border_t_1().border_color(p.divider))
                    .child(
                        div()
                            .h_flex()
                            .items_center()
                            .gap(px(7.))
                            .min_w_0()
                            .child(div().w(px(7.)).h(px(7.)).rounded(px(999.)).bg(if *active {
                                ch
                            } else {
                                p.divider
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(if *active {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if *active { p.ink } else { p.ink_muted })
                                    .truncate()
                                    .child(name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(if *active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .font_features(tnum())
                            .text_color(if *active { p.ink } else { p.ink_muted })
                            .child(format!("{} W", power(*watts))),
                    ),
            );
        }

        let meta_line = if let Some(f) = &m.facts
            && let Some(s) = &m.snapshot
        {
            Some(format!("{} · {}", f.product_family, stamp(s.time)))
        } else if d.demo {
            Some("CP-02S · Demo".into())
        } else {
            None
        };

        div()
            .size_full()
            .v_flex()
            .bg(p.canvas)
            .text_color(p.ink)
            .child(
                div()
                    .v_flex()
                    .flex_1()
                    .min_h_0()
                    .p(px(12.))
                    .gap(px(10.))
                    .child(
                        card(&p)
                            .p(px(12.))
                            .gap(px(8.))
                            .child(
                                div()
                                    .h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .h_flex()
                                            .items_baseline()
                                            .gap(px(6.))
                                            .child(brand_mark(&p, 22.))
                                            .child(
                                                div()
                                                    .h_flex()
                                                    .items_baseline()
                                                    .gap(px(3.))
                                                    .font_features(tnum())
                                                    .child(
                                                        div()
                                                            .text_2xl()
                                                            .font_weight(FontWeight::BOLD)
                                                            .child(if fresh {
                                                                power(d.total_watts())
                                                            } else {
                                                                "—".into()
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(p.ink_muted)
                                                            .child("W"),
                                                    ),
                                            ),
                                    )
                                    .child(status_pill(&p, tone, label, fresh)),
                            )
                            .when(fresh, |this| {
                                this.child(power_bus_bar(
                                    &p,
                                    segments,
                                    f64::from(budget.max(1)),
                                    7.,
                                ))
                            })
                            .when_some(meta_line, |this, line| {
                                this.child(
                                    div()
                                        .h_flex()
                                        .justify_between()
                                        .text_xs()
                                        .font_features(tnum())
                                        .text_color(p.ink_muted)
                                        .child(line)
                                        .child(format!("{budget} W")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("widget-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .when(!rows.is_empty(), |this| this.child(list)),
                    ),
            )
            .child(
                div()
                    .h_flex()
                    .flex_shrink_0()
                    .justify_between()
                    .px(px(10.))
                    .py(px(6.))
                    .bg(p.surface_subtle)
                    .border_t_1()
                    .border_color(p.hairline)
                    .child(
                        Button::new("widget-refresh")
                            .ghost()
                            .small()
                            .icon(IconName::RotateCw)
                            .label(d.text("刷新", "Refresh"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.desktop.update(cx, |d, cx| d.refresh(cx))
                            })),
                    )
                    .child(
                        Button::new("widget-console")
                            .ghost()
                            .small()
                            .icon(IconName::Settings)
                            .label(d.text("控制中心", "Console"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let _ = Desktop::show_settings(&this.desktop, cx);
                            })),
                    ),
            )
    }
}
