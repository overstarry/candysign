use crate::device::{Action, Facts, Sample, tr};
use anyhow::{Result, anyhow, ensure};
use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub name: String,
    pub steps: Vec<Action>,
}

impl Scene {
    pub fn validate(&self, f: &Facts, tools: &BTreeSet<String>) -> Result<()> {
        check_name(&self.name)?;
        ensure!(
            (1..=16).contains(&self.steps.len()),
            "场景需要 1–16 步 / Expected 1–16 steps"
        );
        for a in &self.steps {
            let (tool, _) = a.request(f)?;
            ensure!(
                tools.contains(tool),
                "工具不可用 / Tool unavailable: {tool}"
            );
        }
        Ok(())
    }
    pub fn summary(&self, f: &Facts, en: bool) -> String {
        self.steps
            .iter()
            .map(|s| {
                if s.request(f).is_ok() {
                    s.label(f, en)
                } else {
                    tr(en, "操作不可用", "Unavailable").into()
                }
            })
            .collect::<Vec<_>>()
            .join(" → ")
    }
}

pub fn presets(f: &Facts, en: bool, priority: usize) -> Vec<Scene> {
    use Action::*;
    let mut presets = vec![];
    let mut add = |zh, english, steps| {
        presets.push(Scene {
            name: tr(en, zh, english).into(),
            steps,
        })
    };
    add(
        "日常办公",
        "Office",
        vec![Strategy(0), Temperature(0), Brightness("中".into())],
    );
    let mut night = vec![Brightness("低".into())];
    if f.mirror() {
        night.push(Chime(false));
    }
    night.push(Temperature(1));
    add("夜间静音", "Quiet night", night);
    if let Some(spec) = f.ports.get(priority)
        && spec.name.starts_with('C')
    {
        let mut w = vec![18u32; f.ports.len()];
        let left = f.max_power_budget.saturating_sub((w.len() as u32 - 1) * 18);
        w[priority] = left.min(spec.power).min(80);
        let mut extra = left - w[priority];
        for (i, p) in f.ports.iter().enumerate() {
            if i != priority && p.name.starts_with('C') {
                let part = extra.min(p.power.saturating_sub(18));
                w[i] += part;
                extra -= part;
            }
        }
        if w[priority] >= 18 && Action::Allocation(w.clone()).request(f).is_ok() {
            add("笔电优先", "Laptop first", vec![Allocation(w)]);
        }
    }
    add("小家电", "Small appliances", vec![Strategy(6)]);
    if f.mirror() {
        add(
            "桌面简洁",
            "Minimal display",
            vec![Mode("功率显示优先".into()), Chime(false)],
        );
    }
    presets
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Trigger {
    Daily(u16),
    Connected(usize),
    Low(usize),
    Protocol(usize),
}
impl Trigger {
    pub fn label(&self, f: &Facts, en: bool) -> String {
        let port = |n: usize| {
            f.ports
                .get(n.saturating_sub(1))
                .map_or("?", |p| p.name.as_str())
        };
        match *self {
            Self::Daily(m) => format!("{} {:02}:{:02}", tr(en, "每天", "Daily"), m / 60, m % 60),
            Self::Connected(n) => format!("{} · {}", port(n), tr(en, "接入设备", "Connected")),
            Self::Low(n) => format!(
                "{} · {}",
                port(n),
                tr(
                    en,
                    "充电后连续 5 分钟 < 1 W",
                    "<1 W for 5 min after charging"
                )
            ),
            Self::Protocol(n) => {
                format!("{} · {}", port(n), tr(en, "协议变化", "Protocol changed"))
            }
        }
    }
    pub fn time(value: &str) -> Result<Self> {
        let time = chrono::NaiveTime::parse_from_str(value.trim(), "%H:%M")
            .map_err(|_| anyhow!("请输入 HH:MM / Invalid time"))?;
        Ok(Self::Daily((time.hour() * 60 + time.minute()) as u16))
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub trigger: Trigger,
    pub scene: Option<Scene>,
    pub enabled: bool,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub aliases: Vec<String>,
    pub scenes: Vec<Scene>,
    pub rules: Vec<Rule>,
    pub legacy: bool,
}
impl Profile {
    pub fn port_name(&self, f: &Facts, i: usize) -> String {
        let name = &f.ports[i].name;
        self.aliases
            .get(i)
            .filter(|a| !a.is_empty())
            .map_or_else(|| name.clone(), |a| format!("{name} · {a}"))
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Book {
    pub active: String,
    pub devices: BTreeMap<String, Profile>,
}
fn check_name(name: &str) -> Result<()> {
    ensure!(
        (1..=40).contains(&name.trim().chars().count()) && !name.chars().any(char::is_control),
        "名称需为 1–40 个可见字符 / Invalid name"
    );
    Ok(())
}
impl Book {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("devices.json");
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let b: Self = serde_json::from_reader(fs::File::open(path)?)
            .map_err(|_| anyhow!("设备配置损坏 / Invalid device profiles"))?;
        ensure!(
            b.devices.contains_key(&b.active)
                && b.devices
                    .keys()
                    .all(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit())),
            "Invalid profile identity"
        );
        Ok(b)
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join("devices.json"))?;
        Ok(())
    }
    pub fn bind(&mut self, key: &str, f: &Facts, legacy: bool) {
        self.active = key.into();
        let p = self
            .devices
            .entry(key.to_owned())
            .or_insert_with(|| Profile {
                name: format!(
                    "{} · {}",
                    f.friendly_name_en,
                    key.chars().take(6).collect::<String>()
                ),
                ..Default::default()
            });
        p.legacy = legacy;
    }
}

pub enum Edit {
    Rename(String, Vec<String>),
    SaveScene(Scene),
    RemoveScene(usize),
    SaveRule(Option<usize>, Rule),
    RemoveRule(usize),
}

impl Profile {
    pub fn edit(&mut self, edit: Edit, f: &Facts, tools: &BTreeSet<String>) -> Result<()> {
        match edit {
            Edit::Rename(name, aliases) => {
                check_name(&name)?;
                ensure!(aliases.len() == f.ports.len(), "Port map changed");
                for a in &aliases {
                    if !a.is_empty() {
                        check_name(a)?;
                    }
                }
                self.name = name;
                self.aliases = aliases;
            }
            Edit::SaveScene(s) => {
                s.validate(f, tools)?;
                ensure!(
                    !self.scenes.iter().any(|v| v.name == s.name),
                    "同名场景已存在 / Name already used"
                );
                self.scenes.push(s);
            }
            Edit::RemoveScene(index) => {
                ensure!(index < self.scenes.len(), "Unknown scene");
                self.scenes.remove(index);
            }
            Edit::SaveRule(index, r) => {
                match r.trigger {
                    Trigger::Daily(m) => ensure!(m < 1440, "Invalid time"),
                    Trigger::Low(n) | Trigger::Protocol(n) | Trigger::Connected(n) => {
                        ensure!((1..=f.ports.len()).contains(&n), "Unknown port")
                    }
                }
                if r.enabled
                    && let Some(s) = &r.scene
                {
                    s.validate(f, tools)?;
                }
                if let Some(i) = index {
                    *self
                        .rules
                        .get_mut(i)
                        .ok_or_else(|| anyhow!("Unknown rule"))? = r;
                } else {
                    self.rules.push(r);
                }
            }
            Edit::RemoveRule(i) => {
                ensure!(i < self.rules.len(), "Unknown rule");
                self.rules.remove(i);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Engine {
    low: BTreeMap<usize, i64>,
    last: BTreeMap<usize, i64>,
}
impl Engine {
    pub fn gap(&mut self) {
        self.low.clear();
    }
    // Evaluate only consecutive MCP observations, never local telemetry or write readbacks.
    pub fn check(&mut self, rules: &[Rule], old: &Sample, new: &Sample) -> Vec<usize> {
        if !old.valid(new.time) || old.time >= new.time {
            self.gap();
            return vec![];
        }
        let Some(time) =
            chrono::DateTime::from_timestamp(new.time, 0).map(|t| t.with_timezone(&Local))
        else {
            return vec![];
        };
        let mut fired = vec![];
        for (i, r) in rules.iter().enumerate().filter(|(_, r)| r.enabled) {
            let hit = match r.trigger {
                Trigger::Daily(m) => {
                    time.hour() * 60 + time.minute() == m as u32
                        && self.last.get(&i).is_none_or(|t| {
                            chrono::DateTime::from_timestamp(*t, 0).is_none_or(|v| {
                                v.with_timezone(&Local).date_naive() != time.date_naive()
                            })
                        })
                }
                Trigger::Connected(n) | Trigger::Low(n) | Trigger::Protocol(n) => {
                    let Some((a, b)) = old
                        .ports
                        .iter()
                        .zip(&new.ports)
                        .find(|(a, b)| a.port == n && b.port == n)
                    else {
                        continue;
                    };
                    match r.trigger {
                        Trigger::Connected(_) => !a.connected && b.connected,
                        Trigger::Protocol(_) => {
                            a.same_load(b)
                                && a.charging
                                && b.charging
                                && a.fc_protocol.is_some()
                                && b.fc_protocol.is_some()
                                && a.fc_protocol != b.fc_protocol
                        }
                        _ => {
                            if !a.same_load(b) || !b.connected || b.watts() >= 1. {
                                self.low.remove(&i);
                                false
                            } else {
                                if a.charging || b.charging {
                                    self.low.entry(i).or_insert(new.time);
                                }
                                self.low.get(&i).is_some_and(|since| {
                                    new.time - *since >= 300
                                        && self.last.get(&i).is_none_or(|t| t < since)
                                })
                            }
                        }
                    }
                }
            };
            if hit && self.last.get(&i).is_none_or(|t| new.time - *t >= 1800) {
                fired.push(i);
                self.last.insert(i, new.time);
            }
        }
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Port, Spec};
    fn facts() -> Facts {
        Facts {
            product_family: "CP-02S".into(),
            friendly_name_en: "Mirror".into(),
            friendly_name_zh: None,
            max_power_budget: 160,
            ports: ["A", "C1", "C2", "C3", "C4"]
                .iter()
                .enumerate()
                .map(|(i, name)| Spec {
                    index: i + 1,
                    name: name.to_string(),
                    power: if i == 0 { 60 } else { 140 },
                })
                .collect(),
        }
    }
    #[test]
    fn profiles_persist_isolated_presets_and_rule_copies() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let id = "a".repeat(64);
        let second = "b".repeat(64);
        let f = facts();
        let mut b = Book::default();
        b.bind(&id, &f, true);
        let mut p = b.devices[&id].clone();
        let scene = presets(&f, false, 1).remove(2);
        assert_eq!(scene.steps, [Action::Allocation(vec![18, 80, 26, 18, 18])]);
        let tools = BTreeSet::from(["set_port_power_allocation".to_owned()]);
        assert!(scene.validate(&f, &BTreeSet::new()).is_err());
        p.edit(Edit::SaveScene(scene.clone()), &f, &tools)?;
        p.edit(
            Edit::SaveRule(
                None,
                Rule {
                    trigger: Trigger::time("22:30")?,
                    scene: Some(scene),
                    enabled: true,
                },
            ),
            &f,
            &tools,
        )?;
        p.edit(Edit::RemoveScene(0), &f, &tools)?;
        b.devices.insert(id.clone(), p);
        b.bind(&second, &f, false);
        b.save(dir.path())?;
        let copy = Book::load(dir.path())?;
        assert_eq!(copy.active, second);
        assert!(copy.devices[&id].legacy);
        assert!(copy.devices[&id].rules[0].scene.is_some());
        assert!(copy.devices[&second].rules.is_empty());
        assert!(Trigger::time("24:01").is_err());
        Ok(())
    }
    #[test]
    fn rules_require_continuity_and_cool_down() {
        let local = Local::now();
        let base = local.timestamp();
        let sample = |t, connected, charging, protocol: &str| Sample {
            time: base + t,
            ports: vec![Port {
                port: 1,
                connected,
                charging,
                fc_protocol: Some(protocol.to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let rules = [
            Trigger::Connected(1),
            Trigger::Protocol(1),
            Trigger::Low(1),
            Trigger::Daily((local.hour() * 60 + local.minute()) as u16),
        ]
        .map(|trigger| Rule {
            trigger,
            scene: None,
            enabled: true,
        });
        let mut e = Engine::default();
        let mut last = sample(0, true, true, "PD");
        assert_eq!(
            e.check(&rules, &sample(-10, false, false, ""), &last),
            [0, 3]
        );
        for i in 1..=18 {
            let s = sample(i * 30, true, true, "PPS");
            if i == 6 {
                e.gap();
            }
            let hit = e.check(&rules, &last, &s);
            assert_eq!(
                hit,
                match i {
                    1 => vec![1],
                    16 => vec![2],
                    _ => vec![],
                }
            );
            last = s;
        }
        assert!(
            e.check(&rules, &last, &sample(700, true, true, "PD"))
                .is_empty()
        );
    }
}
