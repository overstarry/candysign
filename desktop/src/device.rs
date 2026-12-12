use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MAX_AGE: i64 = 75;
pub const READS: [&str; 8] = [
    "get_machine_facts",
    "get_device_info",
    "get_port_details",
    "get_charging_status",
    "get_temperature_mode",
    "get_display_config",
    "get_port_pd_status",
    "get_port_stats",
];

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Spec {
    pub index: usize,
    pub name: String,
    pub power: u32,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Facts {
    pub product_family: String,
    pub friendly_name_en: String,
    pub friendly_name_zh: Option<String>,
    pub max_power_budget: u32,
    pub ports: Vec<Spec>,
}

impl Facts {
    pub fn validate(&mut self) -> Result<()> {
        self.ports.sort_by_key(|p| p.index);
        ensure!(
            (1..=32).contains(&self.ports.len())
                && self.max_power_budget > 0
                && self
                    .ports
                    .iter()
                    .enumerate()
                    .all(|(i, p)| p.index == i + 1 && p.power > 0 && !p.name.is_empty()),
            "Invalid port map"
        );
        Ok(())
    }
    pub fn mirror(&self) -> bool {
        self.product_family
            .replace('-', "")
            .eq_ignore_ascii_case("CP02S")
    }
}

#[derive(Clone, Deserialize, Default, Debug)]
pub struct Info {
    pub app_version: Option<String>,
    pub fpga_version: Option<String>,
    pub rssi: Option<i32>,
    pub channel: Option<u32>,
}

#[derive(Clone, Deserialize, Serialize, Default, PartialEq, Debug)]
pub struct Display {
    pub level: String,
    pub display_mode: Option<String>,
    pub idle_display: Option<String>,
    pub hourly_chime: Option<bool>,
}

#[derive(Clone, Deserialize, Serialize, Default, Debug)]
pub struct Port {
    pub port: usize,
    pub connected: bool,
    #[serde(default)]
    pub charging: bool,
    pub vout_mv: f64,
    pub iout_ma: f64,
    pub vin_mv: Option<f64>,
    pub fc_protocol: Option<String>,
    pub die_temperature: Option<String>,
    pub power_budget: Option<f64>,
    pub session_charge_mwh: Option<f64>,
    pub session_id: Option<u64>,
    pub device_name_en: Option<String>,
    pub device_name_zh: Option<String>,
    pub manufacturer_vid: Option<u32>,
    pub manufacturer_pid: Option<u32>,
}

impl Port {
    pub fn watts(&self) -> f64 {
        self.vout_mv * self.iout_ma / 1e6
    }
    pub fn name(&self, en: bool) -> &str {
        if !self.connected {
            return tr(en, "未连接", "Disconnected");
        }
        if !en
            && let Some(s) = &self.device_name_zh
            && !s.is_empty()
        {
            return s;
        }
        self.device_name_en
            .as_deref()
            .filter(|v| !v.is_empty())
            .unwrap_or(tr(en, "未识别设备", "Unknown device"))
    }
    pub fn status(&self, en: bool) -> &'static str {
        if self.charging {
            tr(en, "充电中", "Charging")
        } else if self.connected {
            tr(en, "已连接 · 未充电", "Connected · Not charging")
        } else {
            tr(en, "端口空闲", "Idle")
        }
    }
    pub fn same_load(&self, next: &Self) -> bool {
        self.port == next.port
            && self.connected == next.connected
            && self.session_id == next.session_id
            && self.manufacturer_vid == next.manufacturer_vid
            && self.manufacturer_pid == next.manufacturer_pid
            && self.device_name_en == next.device_name_en
            && self.device_name_zh == next.device_name_zh
    }
}

pub fn tr<'a>(english: bool, zh: &'a str, en: &'a str) -> &'a str {
    if english { en } else { zh }
}
pub fn power(w: f64) -> String {
    if w > 0. && w < 0.1 {
        format!("{w:.3}")
    } else {
        format!("{w:.1}")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub time: i64,
    pub ports: Vec<Port>,
    pub temperature: Option<u8>,
    pub display: Option<Display>,
    pub pd: Option<BTreeMap<usize, Value>>,
}

impl Sample {
    pub fn valid(&self, now: i64) -> bool {
        (0..MAX_AGE).contains(&(now - self.time))
    }
    pub fn total(&self) -> f64 {
        self.ports.iter().map(Port::watts).sum()
    }
    pub fn assemble(facts: &Facts, mut ports: Vec<Port>, mask: u64, time: i64) -> Result<Self> {
        ports.sort_by_key(|p| p.port);
        ensure!(
            ports.len() == facts.ports.len() && mask >> ports.len() == 0,
            "Incomplete port snapshot"
        );
        for (p, s) in ports.iter_mut().zip(&facts.ports) {
            ensure!(
                p.port == s.index && p.vout_mv >= 0. && p.iout_ma >= 0. && p.watts().is_finite(),
                "Invalid port reading"
            );
            p.charging = mask & (1 << (p.port - 1)) != 0;
            ensure!(!p.charging || p.connected, "Port changed during refresh");
        }
        Ok(Self {
            time,
            ports,
            ..Self::default()
        })
    }
}

#[derive(Clone, Deserialize, Debug)]
pub struct MemorySample {
    pub current_ma: f64,
    pub voltage_mv: f64,
    pub power_mw: Option<f64>,
}
impl MemorySample {
    pub fn watts(&self) -> f64 {
        self.power_mw
            .map(|p| p / 1000.)
            .unwrap_or(self.current_ma * self.voltage_mv / 1e6)
    }
}

pub const LEVELS: [&str; 4] = ["关", "低", "中", "高"];
pub const MODES: [&str; 2] = ["待机动画优先", "功率显示优先"];
pub const IDLE: [&str; 4] = ["流星", "落花", "康威的生命游戏", "时间"];
pub const STRATEGIES: [(u8, &str, &str); 5] = [
    (0, "自由流", "Fast"),
    (1, "慢充", "Slow"),
    (6, "小家电", "USB-A compatibility"),
    (7, "高性能", "High performance"),
    (8, "极速单口", "Single port"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Strategy(u8),
    Temperature(u8),
    Switch(Vec<usize>, bool),
    Allocation(Vec<u32>),
    Brightness(String),
    Mode(String),
    Idle(String),
    Chime(bool),
}

impl Action {
    pub fn request(&self, facts: &Facts) -> Result<(&'static str, Value)> {
        let mirror = facts.mirror();
        Ok(match self {
            Self::Strategy(6) => ("set_usba_charging_mode", json!({})),
            Self::Strategy(s) if STRATEGIES.iter().any(|v| v.0 == *s) => {
                ("set_charging_strategy", json!({"strategy":s}))
            }
            Self::Temperature(m) if *m <= 1 => ("set_temperature_mode", json!({"mode":m})),
            Self::Switch(ids, on) => {
                ensure!(
                    !ids.is_empty()
                        && ids.windows(2).all(|w| w[0] < w[1])
                        && ids.iter().all(|n| (1..=facts.ports.len()).contains(n)),
                    "Invalid port selection"
                );
                (
                    if *on { "turn_on_port" } else { "turn_off_port" },
                    json!({"ports":ids}),
                )
            }
            Self::Allocation(w) => {
                ensure!(
                    w.len() == facts.ports.len()
                        && w.iter()
                            .zip(&facts.ports)
                            .all(|(&v, s)| v == 0 || (18..=s.power).contains(&v))
                        && w.iter().map(|x| u64::from(*x)).sum::<u64>()
                            <= u64::from(facts.max_power_budget),
                    "Invalid power allocation"
                );
                ("set_port_power_allocation", json!({"power_allocation":w}))
            }
            Self::Brightness(s) if LEVELS.contains(&s.as_str()) => {
                ("set_display_intensity", json!({"level":s}))
            }
            Self::Mode(s) if mirror && MODES.contains(&s.as_str()) => {
                ("set_status_display_mode", json!({"mode":s}))
            }
            Self::Idle(s) if mirror && IDLE.contains(&s.as_str()) => {
                ("set_idle_display", json!({"idle_display":s}))
            }
            Self::Chime(b) if mirror => ("set_hourly_chime", json!({"enabled":b})),
            _ => anyhow::bail!("Unsupported control value"),
        })
    }

    pub fn readable(&self) -> bool {
        !matches!(
            self,
            Self::Strategy(_) | Self::Switch(..) | Self::Allocation(_)
        )
    }
    pub fn confirmed(&self, before: &Sample, after: &Sample) -> bool {
        let display = after.display.as_ref();
        match self {
            Self::Temperature(v) => after.temperature == Some(*v),
            Self::Brightness(v) => display.is_some_and(|s| s.level == *v),
            Self::Mode(v) => display.is_some_and(|s| s.display_mode.as_ref() == Some(v)),
            Self::Idle(v) => display.is_some_and(|s| s.idle_display.as_ref() == Some(v)),
            Self::Chime(v) => display.is_some_and(|s| {
                s.hourly_chime == Some(*v)
                    && s.idle_display.is_some()
                    && before
                        .display
                        .as_ref()
                        .is_some_and(|b| b.idle_display == s.idle_display)
            }),
            _ => false,
        }
    }

    pub fn label(&self, facts: &Facts, en: bool) -> String {
        let name = |i: usize| facts.ports[i - 1].name.as_str();
        match self {
            Self::Strategy(n) => STRATEGIES
                .iter()
                .find(|x| x.0 == *n)
                .map(|(_, zh, eng)| format!("{} ({n})", tr(en, zh, eng)))
                .unwrap_or_default(),
            Self::Temperature(n) => format!(
                "{} ({n})",
                if *n == 0 {
                    tr(en, "功率优先", "Power priority")
                } else {
                    tr(en, "温度优先", "Temperature priority")
                }
            ),
            Self::Switch(ids, on) => format!(
                "{} {}",
                if *on {
                    tr(en, "开启", "Turn on")
                } else {
                    tr(en, "关闭供电", "Turn off")
                },
                ids.iter().map(|i| name(*i)).collect::<Vec<_>>().join(", ")
            ),
            Self::Allocation(w) => w
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    format!(
                        "{} {}",
                        name(i + 1),
                        if *v == 0 {
                            tr(en, "关口", "OFF").to_owned()
                        } else {
                            format!("{v} W")
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(" · "),
            Self::Brightness(s) => format!("{} · {s}", tr(en, "亮度", "Brightness")),
            Self::Mode(s) => format!("{} · {s}", tr(en, "屏显", "Display")),
            Self::Idle(s) => format!("{} · {s}", tr(en, "待机", "Idle")),
            Self::Chime(b) => format!(
                "{} · {}",
                tr(en, "整点报时", "Hourly chime"),
                if *b {
                    tr(en, "开", "On")
                } else {
                    tr(en, "关", "Off")
                }
            ),
        }
    }
}
