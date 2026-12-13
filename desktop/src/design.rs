use crate::device;
use crate::history::Point as ReadingPoint;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme, Icon, StyledExt, Theme, ThemeConfig, ThemeConfigColors, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::rc::Rc;

/// Semantic tone for badges, banners, and status indicators.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Brand,
    Ok,
    Warn,
    Danger,
    Info,
}

/// CandySign design tokens resolved for the active appearance (Light or Dark).
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub canvas: Hsla,
    pub surface: Hsla,
    pub surface_subtle: Hsla,
    pub surface_hover: Hsla,
    pub well: Hsla,
    pub sidebar: Hsla,
    pub ink: Hsla,
    pub ink_secondary: Hsla,
    pub ink_muted: Hsla,
    pub hairline: Hsla,
    pub divider: Hsla,
    pub brand: Hsla,
    pub brand_strong: Hsla,
    pub brand_soft: Hsla,
    pub brand_border: Hsla,
    pub ok: Hsla,
    pub ok_soft: Hsla,
    pub ok_border: Hsla,
    pub warn: Hsla,
    pub warn_soft: Hsla,
    pub warn_border: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub danger_border: Hsla,
    pub info: Hsla,
    pub info_soft: Hsla,
    pub info_border: Hsla,
}

fn hex(rgb_hex: u32) -> Hsla {
    rgb(rgb_hex).into()
}

fn hex_alpha(rgb_hex: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = rgb(rgb_hex).into();
    c.a = alpha;
    c
}

impl Palette {
    pub fn of(cx: &App) -> Self {
        Self::from_dark(cx.theme().is_dark())
    }

    pub fn from_dark(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                canvas: hex(0x111110),
                surface: hex(0x1A1917),
                surface_subtle: hex(0x211F1D),
                surface_hover: hex(0x272522),
                well: hex(0x141312),
                sidebar: hex(0x151413),
                ink: hex(0xF4F1EC),
                ink_secondary: hex(0xABA49B),
                ink_muted: hex(0x7A746C),
                hairline: hex(0x2C2925),
                divider: hex(0x24221F),
                brand: hex(0xF97316),
                brand_strong: hex(0xFB923C),
                brand_soft: hex_alpha(0xF97316, 0.16),
                brand_border: hex_alpha(0xF97316, 0.38),
                ok: hex(0x34D399),
                ok_soft: hex_alpha(0x10B981, 0.16),
                ok_border: hex_alpha(0x34D399, 0.35),
                warn: hex(0xFBBF24),
                warn_soft: hex_alpha(0xF59E0B, 0.16),
                warn_border: hex_alpha(0xFBBF24, 0.36),
                danger: hex(0xF87171),
                danger_soft: hex_alpha(0xEF4444, 0.16),
                danger_border: hex_alpha(0xF87171, 0.36),
                info: hex(0x60A5FA),
                info_soft: hex_alpha(0x3B82F6, 0.16),
                info_border: hex_alpha(0x60A5FA, 0.36),
            }
        } else {
            Self {
                dark: false,
                canvas: hex(0xF5F3EE),
                surface: hex(0xFFFFFF),
                surface_subtle: hex(0xFAF8F5),
                surface_hover: hex(0xF3F0EA),
                well: hex(0xF1EEE8),
                sidebar: hex(0xECE9E2),
                ink: hex(0x191715),
                ink_secondary: hex(0x57524C),
                ink_muted: hex(0x7C766E),
                hairline: hex(0xE3DED5),
                divider: hex(0xECE8E0),
                brand: hex(0xE05206),
                brand_strong: hex(0xC2410C),
                brand_soft: hex(0xFFF3EB),
                brand_border: hex(0xFCD6BD),
                ok: hex(0x059669),
                ok_soft: hex(0xECFDF5),
                ok_border: hex(0xA7F3D0),
                warn: hex(0xB45309),
                warn_soft: hex(0xFFFBEB),
                warn_border: hex(0xFDE68A),
                danger: hex(0xDC2626),
                danger_soft: hex(0xFEF2F2),
                danger_border: hex(0xFECACA),
                info: hex(0x2563EB),
                info_soft: hex(0xEFF6FF),
                info_border: hex(0xBFDBFE),
            }
        }
    }

    /// Per-port electrical channel color, consistent across bars, badges, and charts.
    pub fn port_color(&self, index: usize) -> Hsla {
        let colors = if self.dark {
            [
                hex(0x60A5FA), // A  - Cobalt
                hex(0xFB923C), // C1 - Signal Orange
                hex(0x34D399), // C2 - Emerald
                hex(0xA78BFA), // C3 - Violet
                hex(0xFB7185), // C4 - Rose
            ]
        } else {
            [
                hex(0x2563EB), // A  - Cobalt
                hex(0xEA580C), // C1 - Signal Orange
                hex(0x059669), // C2 - Emerald
                hex(0x7C3AED), // C3 - Violet
                hex(0xE11D48), // C4 - Rose
            ]
        };
        colors[index % colors.len()]
    }

    pub fn port_soft(&self, index: usize) -> Hsla {
        let mut c = self.port_color(index);
        c.a = if self.dark { 0.18 } else { 0.12 };
        c
    }

    pub fn port_border(&self, index: usize) -> Hsla {
        let mut c = self.port_color(index);
        c.a = if self.dark { 0.42 } else { 0.30 };
        c
    }

    pub fn tone_colors(&self, tone: Tone) -> (Hsla, Hsla, Hsla) {
        match tone {
            Tone::Neutral => (self.ink_secondary, self.well, self.hairline),
            Tone::Brand => (self.brand_strong, self.brand_soft, self.brand_border),
            Tone::Ok => (self.ok, self.ok_soft, self.ok_border),
            Tone::Warn => (self.warn, self.warn_soft, self.warn_border),
            Tone::Danger => (self.danger, self.danger_soft, self.danger_border),
            Tone::Info => (self.info, self.info_soft, self.info_border),
        }
    }

    pub fn temperature_tone(&self, temp: Option<&str>) -> Tone {
        match temp.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("cool" | "cold" | "low") => Tone::Ok,
            Some("moderate" | "normal") => Tone::Neutral,
            Some("warm") => Tone::Warn,
            Some("hot" | "high" | "overheat") => Tone::Danger,
            _ => Tone::Neutral,
        }
    }
}

/// Install CandySign's bespoke Daylight Ceramic & Obsidian Instrument themes into gpui-kit.
pub fn install_theme(cx: &mut App) {
    let mut light_colors = ThemeConfigColors::default();
    light_colors.background = Some("#F5F3EE".into());
    light_colors.foreground = Some("#191715".into());
    light_colors.border = Some("#E3DED5".into());
    light_colors.input = Some("#D4CEC3".into());
    light_colors.ring = Some("#EA580C".into());
    light_colors.muted = Some("#ECE9E2".into());
    light_colors.muted_foreground = Some("#66615B".into());
    light_colors.primary = Some("#E05206".into());
    light_colors.primary_hover = Some("#C94704".into());
    light_colors.primary_active = Some("#B03D03".into());
    light_colors.primary_foreground = Some("#FFFFFF".into());
    light_colors.secondary = Some("#FFFFFF".into());
    light_colors.secondary_hover = Some("#FAF8F5".into());
    light_colors.secondary_active = Some("#FFE6D4".into());
    light_colors.secondary_foreground = Some("#191715".into());
    light_colors.accent = Some("#FFF3EB".into());
    light_colors.accent_foreground = Some("#C2410C".into());
    light_colors.list_active = Some("#FFF3EB".into());
    light_colors.list_active_border = Some("#FCD6BD".into());
    light_colors.sidebar = Some("#ECE9E2".into());
    light_colors.sidebar_border = Some("#DFDAD0".into());
    light_colors.sidebar_foreground = Some("#191715".into());
    light_colors.sidebar_accent = Some("#FFFFFF".into());
    light_colors.sidebar_accent_foreground = Some("#191715".into());
    light_colors.sidebar_primary = Some("#E05206".into());
    light_colors.sidebar_primary_foreground = Some("#FFFFFF".into());
    light_colors.slider_bar = Some("#E05206".into());
    light_colors.slider_thumb = Some("#FFFFFF".into());

    let mut light = ThemeConfig::default();
    light.is_default = true;
    light.name = "CandySign Ceramic".into();
    light.mode = ThemeMode::Light;
    light.radius = Some(8);
    light.radius_lg = Some(12);
    light.colors = light_colors;

    let mut dark_colors = ThemeConfigColors::default();
    dark_colors.background = Some("#111110".into());
    dark_colors.foreground = Some("#F4F1EC".into());
    dark_colors.border = Some("#2C2925".into());
    dark_colors.input = Some("#38342F".into());
    dark_colors.ring = Some("#F97316".into());
    dark_colors.muted = Some("#1B1A18".into());
    dark_colors.muted_foreground = Some("#9B958C".into());
    dark_colors.primary = Some("#EA580C".into());
    dark_colors.primary_hover = Some("#F97316".into());
    dark_colors.primary_active = Some("#C2410C".into());
    dark_colors.primary_foreground = Some("#FFFFFF".into());
    dark_colors.secondary = Some("#211F1D".into());
    dark_colors.secondary_hover = Some("#2A2724".into());
    dark_colors.secondary_active = Some("#422513".into());
    dark_colors.secondary_foreground = Some("#F4F1EC".into());
    dark_colors.accent = Some("#2E1D12".into());
    dark_colors.accent_foreground = Some("#FB923C".into());
    dark_colors.list_active = Some("#2E1D12".into());
    dark_colors.list_active_border = Some("#6E3717".into());
    dark_colors.sidebar = Some("#151413".into());
    dark_colors.sidebar_border = Some("#262420".into());
    dark_colors.sidebar_foreground = Some("#F4F1EC".into());
    dark_colors.sidebar_accent = Some("#23211E".into());
    dark_colors.sidebar_accent_foreground = Some("#F4F1EC".into());
    dark_colors.sidebar_primary = Some("#F97316".into());
    dark_colors.sidebar_primary_foreground = Some("#FFFFFF".into());
    dark_colors.slider_bar = Some("#F97316".into());
    dark_colors.slider_thumb = Some("#F4F1EC".into());

    let mut dark = ThemeConfig::default();
    dark.is_default = true;
    dark.name = "CandySign Obsidian".into();
    dark.mode = ThemeMode::Dark;
    dark.radius = Some(8);
    dark.radius_lg = Some(12);
    dark.colors = dark_colors;

    let mode = Theme::global(cx).mode;
    Theme::update(cx, |theme| {
        theme.light_theme = Rc::new(light);
        theme.dark_theme = Rc::new(dark);
    });
    Theme::change(mode, None, cx);
}

/// Tabular numerals (`tnum`) so live watt/volt/amp/time updates never jitter horizontally.
pub fn tnum() -> FontFeatures {
    FontFeatures(vec![("tnum".into(), 1)].into())
}

/// Elevated hardware card container with subtle hairline border and soft shadow.
pub fn card(p: &Palette) -> Div {
    let base = div()
        .v_flex()
        .w_full()
        .rounded(px(12.))
        .bg(p.surface)
        .border_1()
        .border_color(p.hairline);
    if p.dark {
        base
    } else {
        base.shadow(vec![BoxShadow {
            color: hex_alpha(0x181410, 0.045),
            offset: point(px(0.), px(1.)),
            blur_radius: px(3.),
            spread_radius: px(0.),
            inset: false,
        }])
    }
}

/// Recessed instrument well for charts, telemetry metric tiles, and readouts.
pub fn well(p: &Palette) -> Div {
    div()
        .rounded(px(9.))
        .bg(p.well)
        .border_1()
        .border_color(p.divider)
}

/// Iconic CandySign orange squircle brand emblem matching AppIcon-v1.
pub fn brand_mark(p: &Palette, size_px: f32) -> Div {
    let icon_size = (size_px * 0.54).round();
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px((size_px * 0.28).round()))
        .bg(linear_gradient(
            145.,
            linear_color_stop(hex(0xFB923C), 0.),
            linear_color_stop(if p.dark { hex(0xEA580C) } else { hex(0xDC4C04) }, 1.),
        ))
        .shadow(vec![BoxShadow {
            color: hex_alpha(0xEA580C, if p.dark { 0.35 } else { 0.25 }),
            offset: point(px(0.), px(2.)),
            blur_radius: px(6.),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(
            Icon::new(IconName::Zap)
                .size(px(icon_size))
                .text_color(hex(0xFFFBF7)),
        )
}

/// Semantic status pill with optional live dot. Text always carries the state meaning.
pub fn status_pill(p: &Palette, tone: Tone, label: impl Into<SharedString>, show_dot: bool) -> Div {
    let (fg, bg, bd) = p.tone_colors(tone);
    div()
        .h_flex()
        .flex_shrink_0()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .py(px(3.))
        .rounded(px(999.))
        .bg(bg)
        .border_1()
        .border_color(bd)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .when(show_dot, |this| {
            this.child(div().w(px(6.)).h(px(6.)).rounded(px(999.)).bg(fg))
        })
        .child(label.into())
}

/// Compact inline pill tag for protocols, thermal states, model codes, and metadata.
pub fn tag_pill(p: &Palette, tone: Tone, label: impl Into<SharedString>) -> Div {
    let (fg, bg, bd) = p.tone_colors(tone);
    div()
        .h_flex()
        .flex_shrink_0()
        .items_center()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(6.))
        .bg(bg)
        .border_1()
        .border_color(bd)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .child(label.into())
}

/// Tactile port channel badge (A / C1 / C2 / C3 / C4) with electrical state encoding.
pub fn port_badge(
    p: &Palette,
    index: usize,
    name: impl Into<SharedString>,
    charging: bool,
    connected: bool,
) -> Div {
    let ch = p.port_color(index);
    let (bg, fg, bd) = if charging {
        (p.port_soft(index), ch, p.port_border(index))
    } else if connected {
        (p.well, p.ink_secondary, p.hairline)
    } else {
        (p.surface_subtle, p.ink_muted, p.divider)
    };
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .w(px(34.))
        .h(px(26.))
        .rounded(px(7.))
        .bg(bg)
        .border_1()
        .border_color(bd)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .child(name.into())
}

/// Section header inside cards with icon, semibold title, and optional subtitle.
pub fn section_header(
    p: &Palette,
    icon: IconName,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
) -> Div {
    div()
        .v_flex()
        .gap(px(3.))
        .child(
            div()
                .h_flex()
                .items_center()
                .gap(px(7.))
                .child(Icon::new(icon).size(px(14.)).text_color(p.brand))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .child(title.into()),
                ),
        )
        .when_some(subtitle, |this, sub| {
            this.child(div().text_xs().text_color(p.ink_muted).child(sub))
        })
}

/// Compact recessed metric readout tile (Voltage, Current, Temp, Energy, etc.).
pub fn metric_tile(
    p: &Palette,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    accent: Option<Hsla>,
) -> Div {
    well(p)
        .v_flex()
        .flex_1()
        .min_w(px(80.))
        .px(px(10.))
        .py(px(7.))
        .gap(px(2.))
        .child(div().text_xs().text_color(p.ink_muted).child(label.into()))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .font_features(tnum())
                .text_color(accent.unwrap_or(p.ink))
                .child(value.into()),
        )
}

/// Structured callout banner for warnings, errors, armed automation, and notices.
pub fn banner(
    p: &Palette,
    tone: Tone,
    icon: IconName,
    title: impl Into<SharedString>,
    detail: Option<SharedString>,
) -> Div {
    let (fg, bg, bd) = p.tone_colors(tone);
    div()
        .h_flex()
        .w_full()
        .items_center()
        .gap(px(9.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(10.))
        .bg(bg)
        .border_1()
        .border_color(bd)
        .child(Icon::new(icon).size(px(15.)).text_color(fg).flex_shrink_0())
        .child(
            div()
                .v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .child(title.into()),
                )
                .when_some(detail, |this, d| {
                    this.child(div().text_xs().text_color(p.ink_secondary).child(d))
                }),
        )
}

/// Micro utilization bar showing port load relative to its rated maximum.
pub fn port_utilization_bar(p: &Palette, watts: f64, max_watts: u32, color: Hsla) -> Div {
    let ratio = (watts / f64::from(max_watts.max(1))).clamp(0., 1.) as f32;
    div()
        .w(px(56.))
        .h(px(3.))
        .rounded(px(999.))
        .bg(p.divider)
        .overflow_hidden()
        .when(ratio > 0.005, |this| {
            this.child(
                div()
                    .h_full()
                    .w(relative(ratio.max(0.06)))
                    .rounded(px(999.))
                    .bg(color),
            )
        })
}

/// Hardware-grade multi-segment power bus bar showing each active port's share of total budget.
pub fn power_bus_bar(
    p: &Palette,
    segments: Vec<(usize, f64)>,
    budget: f64,
    height: f32,
) -> impl IntoElement {
    let track = p.well;
    let track_border = p.divider;
    let tick_color = if p.dark {
        hex_alpha(0xFFFFFF, 0.08)
    } else {
        hex_alpha(0x000000, 0.08)
    };
    let danger = p.danger;
    let denom = budget.max(1.0);
    let total: f64 = segments.iter().map(|(_, w)| (*w).max(0.)).sum();
    let over_budget = total > denom + 0.01;
    let painted: Vec<(f32, Hsla)> = segments
        .into_iter()
        .filter(|(_, w)| *w > 0.05)
        .map(|(idx, w)| {
            let frac = if over_budget {
                (w / total) as f32
            } else {
                (w / denom).clamp(0., 1.) as f32
            };
            (
                frac,
                if over_budget {
                    danger
                } else {
                    p.port_color(idx)
                },
            )
        })
        .collect();

    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let radius = px(height / 2.);
            // Recessed bus track
            window.paint_quad(quad(
                bounds,
                radius,
                track,
                px(1.),
                track_border,
                BorderStyle::Solid,
            ));

            // Quarter-load calibration ticks (25%, 50%, 75%)
            for frac in [0.25f32, 0.5, 0.75] {
                let x = bounds.left() + bounds.size.width * frac;
                let tick = Bounds::new(
                    point(x, bounds.top() + px(2.)),
                    size(px(1.), (bounds.size.height - px(4.)).max(px(1.))),
                );
                window.paint_quad(fill(tick, tick_color));
            }

            // Proportional channel segments with crisp separation
            let inner_pad = px(1.5);
            let inner_w = (bounds.size.width - inner_pad * 2.).max(px(0.));
            let inner_h = (bounds.size.height - inner_pad * 2.).max(px(2.));
            let inner_r = (inner_h / 2.).max(px(2.));
            let gap = px(2.);
            let count = painted.len();
            let total_gaps = if count > 1 {
                gap * (count as f32 - 1.)
            } else {
                px(0.)
            };
            let usable_w = (inner_w - total_gaps).max(px(0.));
            let mut cursor = bounds.left() + inner_pad;

            for (i, &(frac, col)) in painted.iter().enumerate() {
                let raw_w = usable_w * frac;
                let seg_w = raw_w
                    .max(px(4.))
                    .min((bounds.right() - inner_pad - cursor).max(px(0.)));
                if seg_w <= px(0.5) {
                    continue;
                }
                let seg_bounds = Bounds::new(
                    point(cursor, bounds.top() + inner_pad),
                    size(seg_w, inner_h),
                );
                let corners = Corners {
                    top_left: if i == 0 { inner_r } else { px(2.) },
                    bottom_left: if i == 0 { inner_r } else { px(2.) },
                    top_right: if i + 1 == count { inner_r } else { px(2.) },
                    bottom_right: if i + 1 == count { inner_r } else { px(2.) },
                };
                window.paint_quad(fill(seg_bounds, col).corner_radii(corners));
                cursor += seg_w + gap;
            }
        },
    )
    .w_full()
    .h(px(height))
}

/// Precision area-gradient telemetry chart. Never bridges across disconnected segments.
pub fn telemetry_chart(
    p: &Palette,
    lines: Vec<(Vec<ReadingPoint>, Hsla)>,
    from: i64,
    until: i64,
    height: f32,
    show_scale: bool,
) -> impl IntoElement {
    let top = lines
        .iter()
        .flat_map(|(points, _)| points.iter().map(|x| x.watts))
        .fold(0.01_f64, f64::max);
    let nice_top = if top < 1. {
        top
    } else {
        (top * 1.12).max(top + 0.5)
    };
    let grid_color = if p.dark {
        hex_alpha(0xFFFFFF, 0.07)
    } else {
        hex_alpha(0x181410, 0.07)
    };
    let dark = p.dark;
    let well_bg = p.well;
    let well_border = p.divider;
    let muted = p.ink_muted;

    let latest_single = if lines.len() == 1 {
        lines[0].0.last().map(|pt| (pt.watts, lines[0].1))
    } else {
        None
    };

    let chart_canvas = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let pad_x = px(4.);
            let pad_top = px(5.);
            let pad_bottom = px(4.);
            let plot_w = (bounds.size.width - pad_x * 2.).max(px(1.));
            let plot_h = (bounds.size.height - pad_top - pad_bottom).max(px(1.));
            let base_y = bounds.top() + pad_top + plot_h;
            let span = (until - from).max(1) as f32;

            // Subtle horizontal reference gridlines (0%, 50%, 100%)
            if show_scale {
                for frac in [0.0f32, 0.5, 1.0] {
                    let y = base_y - plot_h * frac;
                    let line_b = Bounds::new(point(bounds.left() + pad_x, y), size(plot_w, px(1.)));
                    window.paint_quad(fill(line_b, grid_color));
                }
            }

            let fill_alpha = if dark {
                if lines.len() > 1 { 0.10 } else { 0.18 }
            } else if lines.len() > 1 {
                0.08
            } else {
                0.15
            };

            for (series, color) in &lines {
                if series.is_empty() {
                    continue;
                }
                // Split into contiguous segments so gaps/sleep are never bridged
                let mut groups: Vec<Vec<Point<Pixels>>> = Vec::new();
                let mut current_seg: Option<i64> = None;
                for pt in series {
                    let x_norm = ((pt.at - from) as f32 / span).clamp(0., 1.);
                    let y_norm = (pt.watts / nice_top).clamp(0., 1.) as f32;
                    let pos = point(
                        bounds.left() + pad_x + plot_w * x_norm,
                        base_y - plot_h * y_norm,
                    );
                    if current_seg != Some(pt.segment) {
                        groups.push(vec![pos]);
                        current_seg = Some(pt.segment);
                    } else if let Some(last) = groups.last_mut() {
                        last.push(pos);
                    }
                }

                let mut area_tint = *color;
                area_tint.a = fill_alpha;

                for seg in &groups {
                    if seg.len() >= 2 {
                        let mut area = PathBuilder::fill();
                        area.move_to(point(seg[0].x, base_y));
                        for &pt in seg {
                            area.line_to(pt);
                        }
                        area.line_to(point(seg[seg.len() - 1].x, base_y));
                        area.close();
                        if let Ok(path) = area.build() {
                            window.paint_path(path, area_tint);
                        }
                    }

                    let mut stroke = PathBuilder::stroke(px(1.9));
                    stroke.move_to(seg[0]);
                    if seg.len() == 1 {
                        stroke.line_to(point(seg[0].x + px(1.2), seg[0].y));
                    } else {
                        for &pt in &seg[1..] {
                            stroke.line_to(pt);
                        }
                    }
                    if let Ok(path) = stroke.build() {
                        window.paint_path(path, *color);
                    }
                }

                // Crisp terminal dot at the latest point
                if let Some(&last_pt) = groups.last().and_then(|g| g.last()) {
                    let r = px(2.6);
                    let dot =
                        Bounds::new(point(last_pt.x - r, last_pt.y - r), size(r * 2., r * 2.));
                    window.paint_quad(fill(dot, *color).corner_radii(r));
                }
            }
        },
    )
    .w_full()
    .h(px(height));

    if show_scale {
        div()
            .v_flex()
            .w_full()
            .rounded(px(8.))
            .bg(well_bg)
            .border_1()
            .border_color(well_border)
            .px(px(8.))
            .py(px(6.))
            .gap(px(4.))
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .items_center()
                    .text_xs()
                    .font_features(tnum())
                    .text_color(muted)
                    .child(format!("0 – {} W", device::power(top)))
                    .when_some(latest_single, |this, (w, col)| {
                        this.child(
                            div()
                                .h_flex()
                                .items_center()
                                .gap(px(4.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(col)
                                .child(div().w(px(5.)).h(px(5.)).rounded(px(999.)).bg(col))
                                .child(format!("{} W", device::power(w))),
                        )
                    }),
            )
            .child(chart_canvas)
    } else {
        div().w_full().child(chart_canvas)
    }
}

/// Compact inline sparkline used in overview port rows (no box chrome, just area + line).
pub fn sparkline(
    p: &Palette,
    points: Vec<ReadingPoint>,
    color: Hsla,
    from: i64,
    until: i64,
    width: f32,
    height: f32,
) -> Div {
    let peak = points.iter().map(|pt| pt.watts).fold(0.01_f64, f64::max);
    div()
        .v_flex()
        .w(px(width))
        .gap(px(2.))
        .child(
            div()
                .h_flex()
                .justify_end()
                .text_xs()
                .font_features(tnum())
                .text_color(p.ink_muted)
                .child(format!("↑ {} W", device::power(peak))),
        )
        .child(telemetry_chart(
            p,
            vec![(points, color)],
            from,
            until,
            height,
            false,
        ))
}
