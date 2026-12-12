use crate::device::{Info, Sample, tr};
use serde_json::Value;
use std::collections::HashMap;

fn field<'a>(data: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let map = data.as_object()?;
    keys.iter()
        .find_map(|k| {
            map.get(*k)
                .filter(|v| v.is_boolean() || v.is_string() || v.is_number())
        })
        .or_else(|| map.values().find_map(|x| field(x, keys)))
}

pub fn pd_report(pd: &Value, en: bool) -> Vec<String> {
    let mut lines = Vec::new();
    for (key, zh, english) in [
        ("pd_revision", "PD 版本", "PD revision"),
        ("pdo_id", "供电档位", "PDO"),
        ("cable_name", "线材", "Cable"),
        ("cable_speed", "线材速率", "Cable speed"),
        ("cable_max_current", "线材最大电流", "Cable max current"),
        ("cable_max_voltage", "线材最大电压", "Cable max voltage"),
        ("cable_current_ma", "线材电流 mA", "Cable current mA"),
        ("cable_voltage_mv", "线材电压 mV", "Cable voltage mV"),
        ("cable_active_element", "有源器件", "Active element"),
        ("has_emarker", "E-Marker", "E-Marker"),
        ("pps_supported", "支持 PPS", "PPS supported"),
        ("pps_requested", "请求 PPS", "PPS requested"),
        ("epr_mode_capable", "设备 EPR", "Device EPR"),
        ("cable_epr_mode_capable", "线材 EPR", "Cable EPR"),
        ("capability_mismatch", "能力不匹配", "Capability mismatch"),
        ("has_battery", "电池", "Battery"),
        ("battery_present_capacity", "当前容量", "Present capacity"),
        ("battery_design_capacity", "设计容量", "Design capacity"),
        (
            "battery_last_full_charge_capacity",
            "上次满充容量",
            "Last full capacity",
        ),
    ] {
        if key.starts_with("battery_") && field(pd, &["has_battery"]) == Some(&Value::Bool(false)) {
            continue;
        }
        if let Some(v) = field(pd, &[key]) {
            lines.push(format!(
                "{} · {}",
                tr(en, zh, english),
                v.as_str()
                    .map(String::from)
                    .unwrap_or_else(|| v.to_string())
            ));
        }
    }
    let yes = |k: &str| field(pd, &[k]).and_then(Value::as_bool);
    if yes("epr_mode_capable") == Some(true) && yes("cable_epr_mode_capable") == Some(false) {
        lines.push(
            tr(
                en,
                "设备支持 EPR，线材未声明支持，请核对线材。",
                "Device supports EPR but cable reports no EPR support.",
            )
            .into(),
        );
    }
    if yes("pps_requested") == Some(true) && yes("pps_supported") == Some(false) {
        lines.push(
            tr(
                en,
                "已请求 PPS，但协商报告不支持。",
                "PPS requested but unsupported.",
            )
            .into(),
        );
    }
    if yes("capability_mismatch") == Some(true) {
        lines.push(
            tr(
                en,
                "协商能力不匹配，请检查供电档位及线材。",
                "Capability mismatch. Check cable and requested profile.",
            )
            .into(),
        );
    }
    lines
}

pub fn network(info: &Info, en: bool) -> String {
    match info.rssi {
        Some(r) if r < -80 => format!(
            "{r} dBm · {}",
            tr(en, "信号偏弱，请检查网络", "Weak Wi-Fi signal")
        ),
        Some(r) => format!("{r} dBm"),
        None => "—".into(),
    }
}

#[derive(Default)]
pub struct Detector {
    low: HashMap<usize, i64>,
    last_notice: HashMap<String, i64>,
}
impl Detector {
    pub fn gap(&mut self) {
        self.low.clear()
    }
    pub fn allow(&mut self, msg: &str, now: i64) -> bool {
        if self
            .last_notice
            .get(msg)
            .is_some_and(|t| (0..1800).contains(&(now - *t)))
        {
            return false;
        }
        self.last_notice.insert(msg.into(), now);
        true
    }
    pub fn changes(&mut self, old: &Sample, new: &Sample, names: &[&str], en: bool) -> Vec<String> {
        let mut out = Vec::new();
        if !old.valid(new.time) {
            self.gap();
            return out;
        }
        for ((p, q), name) in old.ports.iter().zip(&new.ports).zip(names) {
            let mut push = |s: &str| out.push(format!("{name} · {s}"));
            if !p.same_load(q) {
                self.low.remove(&q.port);
            }
            if p.connected != q.connected {
                push(if q.connected {
                    tr(en, "设备接入", "Connected")
                } else {
                    tr(en, "设备拔出", "Disconnected")
                });
            }
            if p.charging != q.charging {
                push(if q.charging {
                    tr(en, "开始充电", "Charging started")
                } else {
                    tr(en, "停止充电", "Charging stopped")
                });
            }
            if p.charging && q.charging && p.fc_protocol != q.fc_protocol {
                push(&format!(
                    "{} → {}",
                    p.fc_protocol.as_deref().unwrap_or("—"),
                    q.fc_protocol.as_deref().unwrap_or("—")
                ));
            }
            if p.die_temperature != q.die_temperature
                && let Some(t) = &q.die_temperature
            {
                push(&format!("{} · {t}", tr(en, "温度档", "Temperature")));
            }
            if q.connected
                && q.watts() < 1.
                && (p.charging && p.same_load(q) || q.charging || self.low.contains_key(&q.port))
            {
                let since = self.low.entry(q.port).or_insert(new.time);
                if new.time - *since >= 300 {
                    push(tr(
                        en,
                        "连续 5 分钟低于 1 W，未判定充满",
                        "Below 1 W for 5 min, charge level unknown",
                    ));
                    *since = new.time;
                }
            } else {
                self.low.remove(&q.port);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Port;
    #[test]
    fn only_report_observed_mismatches() {
        let v = serde_json::json!({"details":{"epr_mode_capable":true,"cable_epr_mode_capable":false,"has_battery":false,"battery_present_capacity":50}});
        let lines = pd_report(&v, true).join(" ");
        assert!(lines.contains("no EPR"));
        assert!(!lines.contains("capacity"));
        assert!(pd_report(&serde_json::json!({}), true).is_empty());
    }
    #[test]
    fn low_power_needs_continuous_samples() {
        let mut d = Detector::default();
        let mut old = Sample {
            ports: vec![Port {
                connected: true,
                charging: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        for t in (30..=330).step_by(30) {
            let mut s = old.clone();
            s.time = t;
            let events = d.changes(&old, &s, &["A"], true);
            assert_eq!(!events.is_empty(), t == 330);
            old = s;
        }
        assert!(d.allow("A", 500));
        assert!(!d.allow("A", 520));
        assert!(d.allow("A", 2300));
    }
}
