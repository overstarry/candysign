use crate::{
    automation::{Book, Edit, Engine, Rule, Scene},
    device::{Action, Facts, Info, MemorySample, Sample, tr},
    diagnostics::Detector,
    history::{History, Preferences, Report},
    mcp::{Connection, Outcome, now},
};
use anyhow::{Result, anyhow, ensure};
use chrono::Timelike;
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};
use zeroize::Zeroizing;

pub enum Request {
    Connect(Zeroizing<String>),
    Switch(String),
    Edit(String, Edit),
    Scene(Box<Run>),
    Audit(String, String),
    Refresh(bool),
    Wake,
    Save(Preferences),
    Memory(usize),
    Report(i64, i64),
    Export(i64, i64, bool),
    Write(Box<Approval>),
}
pub struct Run {
    pub key: String,
    pub before: Sample,
    pub scene: Scene,
    pub epoch: u64,
    pub automatic: bool,
}
pub struct Approval {
    pub key: String,
    pub before: Sample,
    pub action: Action,
    pub epoch: u64,
}

pub enum Update {
    Book(Book),
    Triggered(String, usize, Rule),
    Stopped(String, Option<Scene>),
    Preferences(Preferences),
    Device(String, Facts, Info, BTreeSet<String>),
    Configured(bool),
    Sample(Box<Sample>),
    Offline(String),
    Report(Report),
    Memory(usize, Vec<MemorySample>),
    Note(String),
    Applied(Box<Sample>, Outcome, String),
    Done,
}

pub struct Worker {
    tx: mpsc::Sender<Request>,
    pub epoch: Arc<AtomicU64>,
}
impl Worker {
    #[cfg(test)]
    pub fn isolated() -> (Self, mpsc::Receiver<Request>) {
        let (tx, rx) = mpsc::channel();
        (
            Self {
                tx,
                epoch: Arc::new(AtomicU64::new(0)),
            },
            rx,
        )
    }
    pub fn start() -> (Self, async_channel::Receiver<Update>) {
        let (tx, rx) = mpsc::channel();
        let (out, events) = async_channel::unbounded();
        let epoch = Arc::new(AtomicU64::new(0));
        let counter = epoch.clone();
        std::thread::spawn(move || {
            let db = match History::open() {
                Ok(db) => db,
                Err(_) => {
                    let _ = out.send_blocking(Update::Note(
                        "无法打开本地历史库 / Could not open history".into(),
                    ));
                    let _ = out.send_blocking(Update::Done);
                    return;
                }
            };
            let mut service = Service {
                book: Book::default(),
                engine: Engine::default(),
                db,
                out,
                epoch: counter,
                connection: None,
                identity: None,
                previous: None,
                prefs: Preferences::default(),
                detector: Detector::default(),
                offline: false,
                last_extended: 0,
                last_identity: 0,
            };
            if let Err(e) = service.load() {
                service.send(Update::Note(e.to_string()))
            }
            service.send(Update::Done);
            for request in rx {
                let monitor = matches!(request, Request::Refresh(_) | Request::Wake);
                let automation = matches!(request, Request::Scene(_) | Request::Audit(_, _));
                if let Err(e) = service.handle(request) {
                    if monitor {
                        service.fail(e.to_string())
                    } else if automation {
                        service.send(Update::Stopped(e.to_string(), None))
                    } else {
                        service.send(Update::Note(e.to_string()))
                    }
                }
                service.send(Update::Done);
            }
        });
        (Self { tx, epoch }, events)
    }
    pub fn send(&self, r: Request) -> bool {
        self.tx.send(r).is_ok()
    }
    pub fn generation(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
    pub fn invalidate(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }
}

struct Service {
    book: Book,
    engine: Engine,
    db: History,
    out: async_channel::Sender<Update>,
    epoch: Arc<AtomicU64>,
    connection: Option<Connection>,
    identity: Option<(String, Facts)>,
    previous: Option<Sample>,
    prefs: Preferences,
    detector: Detector,
    offline: bool,
    last_extended: i64,
    last_identity: i64,
}

fn credential(key: &str) -> Result<keyring::Entry> {
    let account = if key.is_empty() {
        "mcp".into()
    } else {
        format!("mcp-{key}")
    };
    keyring::Entry::new("com.candysign.desktop", &account)
        .map_err(|_| anyhow!("系统凭据库不可用 / Credential store unavailable"))
}

impl Service {
    fn send(&self, v: Update) {
        let _ = self.out.send_blocking(v);
    }
    fn en(&self) -> bool {
        self.prefs.english.unwrap_or_else(|| {
            !sys_locale::get_locale()
                .unwrap_or_default()
                .to_lowercase()
                .starts_with("zh")
        })
    }
    fn load(&mut self) -> Result<()> {
        self.book = Book::load(&self.db.dir)?;
        self.send(Update::Book(self.book.clone()));
        self.prefs = self.db.prefs()?;
        self.send(Update::Preferences(self.prefs.clone()));
        if let Some((key, facts)) = self.db.last_device()?
            && (self.book.active.is_empty() || key == self.book.active)
        {
            self.send(Update::Device(
                key.clone(),
                facts.clone(),
                Info::default(),
                BTreeSet::new(),
            ));
            self.identity = Some((key, facts));
        }
        let id = self.account(&self.book.active)?;
        match credential(id)?.get_password() {
            Ok(text) => {
                self.connection = Some(Connection::new(&Zeroizing::new(text))?);
                self.send(Update::Configured(true));
                if let Err(e) = self.poll(true) {
                    self.fail(e.to_string());
                }
            }
            Err(keyring::Error::NoEntry) => self.send(Update::Configured(false)),
            Err(_) => anyhow::bail!("无法读取系统凭据 / Credential access denied"),
        }
        Ok(())
    }

    fn notice(&mut self, text: &str) {
        let t = now();
        if let Some((key, _)) = &self.identity
            && self.db.event(key, t, text).is_err()
        {
            self.send(Update::Note("无法保存事件 / Event storage failed".into()));
        }
        if !self.prefs.notifications
            || (self.prefs.quiet_nights && !(7..23).contains(&chrono::Local::now().hour()))
            || !self.detector.allow(text, t)
        {
            return;
        }
        let text = text.to_owned();
        let out = self.out.clone();
        std::thread::spawn(move || {
            if notify_rust::Notification::new()
                .summary("CandySign")
                .body(&text)
                .show()
                .is_err()
            {
                let _ = out.send_blocking(Update::Note(
                    "系统通知未送达 / Notification delivery failed".into(),
                ));
            }
        });
    }

    fn fail(&mut self, msg: String) {
        self.engine.gap();
        if !self.offline {
            self.notice(tr(self.en(), "设备离线", "Device offline"))
        }
        self.offline = true;
        self.db.gap();
        self.detector.gap();
        self.previous = None;
        self.send(Update::Offline(msg));
    }

    fn device(&mut self, id: String, facts: Facts, info: Info) {
        if self
            .identity
            .as_ref()
            .is_none_or(|(key, spec)| *key != id || *spec != facts)
        {
            self.previous = None;
            self.db.gap();
            self.engine = Engine::default();
            self.detector = Detector::default();
            // The live identity must follow the connection even if caching it fails.
            if self.db.remember(&id, &facts).is_err() {
                self.send(Update::Note(
                    "无法缓存设备信息 / Device cache unavailable".into(),
                ));
            }
        }
        self.last_identity = now();
        self.send(Update::Device(
            id.clone(),
            facts.clone(),
            info,
            self.connection.as_ref().unwrap().tools.clone(),
        ));
        self.identity = Some((id, facts));
    }

    fn record(&mut self, s: Sample) -> Result<()> {
        let (key, facts) = self.identity.as_ref().unwrap();
        if self.db.append(key, &s).is_err() {
            self.db.gap();
            self.send(Update::Note(
                "历史写入失败，已断开曲线 / Failed to log sample".into(),
            ));
        }
        if let Some(prev) = &self.previous {
            let names = facts
                .ports
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>();
            let en = self.en();
            for msg in self.detector.changes(prev, &s, &names, en) {
                self.notice(&msg);
            }
        }
        if self.offline {
            self.notice(tr(self.en(), "连接恢复", "Device reconnected"))
        }
        self.offline = false;
        self.previous = Some(s.clone());
        self.send(Update::Sample(Box::new(s)));
        Ok(())
    }

    fn poll(&mut self, full: bool) -> Result<()> {
        let t = now();
        if full || self.previous.is_none() || !(0..300).contains(&(t - self.last_identity)) {
            let (key, facts, info) = self
                .connection
                .as_mut()
                .ok_or_else(|| anyhow!("Not connected"))?
                .identify()?;
            if self.book.active.is_empty() {
                let mut book = self.book.clone();
                book.bind(&key, &facts, true);
                self.save_book(book)?;
            }
            ensure!(
                self.book.active == key,
                "设备身份变化，已停止采样 / Device identity changed"
            );
            self.device(key, facts, info);
        }
        let extended =
            full || self.previous.is_none() || !(0..60).contains(&(t - self.last_extended));
        let facts = &self.identity.as_ref().unwrap().1;
        let mut s = self.connection.as_mut().unwrap().sample(facts, extended)?;
        if extended {
            self.last_extended = s.time
        } else if let Some(p) = &self.previous {
            s.temperature = p.temperature;
            s.display = p.display.clone();
            if p.ports.iter().zip(&s.ports).all(|(a, b)| {
                a.same_load(b) && a.charging == b.charging && a.fc_protocol == b.fc_protocol
            }) {
                s.pd = p.pd.clone();
            } else {
                self.last_extended = 0;
            }
        }
        let key = self.identity.as_ref().unwrap().0.clone();
        let rules = &self.book.devices[&key].rules;
        let triggered = self
            .previous
            .as_ref()
            .map(|old| self.engine.check(rules, old, &s))
            .unwrap_or_default();
        self.record(s)?;
        for i in triggered {
            let rule = self.book.devices[&key].rules[i].clone();
            let label = rule
                .trigger
                .label(&self.identity.as_ref().unwrap().1, self.en());
            let msg = format!(
                "{} · {} · {}",
                tr(self.en(), "规则触发", "Rule triggered"),
                label,
                rule.scene
                    .as_ref()
                    .map_or(tr(self.en(), "提醒", "Notify"), |s| s.name.as_str())
            );
            self.notice(&msg);
            self.send(Update::Triggered(key.clone(), i, rule));
        }
        Ok(())
    }
    fn handle(&mut self, request: Request) -> Result<()> {
        match request {
            Request::Connect(raw) => self.connect(raw, None)?,
            Request::Switch(id) => {
                ensure!(self.book.devices.contains_key(&id), "Unknown profile");
                let raw = credential(self.account(&id)?)?
                    .get_password()
                    .map_err(|_| anyhow!("凭据不可用，请重新验证 / Credential unavailable"))?;
                self.connect(Zeroizing::new(raw), Some(&id))?;
            }
            Request::Edit(id, edit) => {
                let (key, f) = self
                    .identity
                    .as_ref()
                    .ok_or_else(|| anyhow!("Missing device"))?;
                ensure!(key == &id && self.book.active == id, "Profile changed");
                let tools = self
                    .connection
                    .as_ref()
                    .map(|c| c.tools.clone())
                    .unwrap_or_default();
                let mut book = self.book.clone();
                let profile = book
                    .devices
                    .get_mut(&id)
                    .ok_or_else(|| anyhow!("Unknown device"))?;
                profile.edit(edit, f, &tools)?;
                self.save_book(book)?;
                self.engine = Engine::default();
                self.send(Update::Note(tr(self.en(), "已保存", "Saved").into()));
            }
            Request::Scene(job) => self.run_scene(*job)?,
            Request::Audit(key, msg) => {
                ensure!(key == self.book.active, "Profile changed");
                self.db.event(&key, now(), &msg)?;
            }
            Request::Save(p) => {
                self.db.save(&p)?;
                self.prefs = p;
            }
            Request::Refresh(full) => self.poll(full)?,
            Request::Wake => {
                self.engine.gap();
                self.db.gap();
                self.detector.gap();
                self.previous = None;
                self.poll(true)?;
            }
            other => {
                let (id, facts) = self.identity.as_ref().ok_or_else(|| anyhow!("No device"))?;
                match other {
                    Request::Memory(port) => {
                        ensure!((1..=facts.ports.len()).contains(&port), "Invalid port");
                        let d = self
                            .connection
                            .as_mut()
                            .ok_or_else(|| anyhow!("No connection"))?
                            .memory(port)?;
                        self.send(Update::Memory(port, d));
                    }
                    Request::Report(start, end) => {
                        self.send(Update::Report(self.db.report(id, start, end)?))
                    }
                    Request::Export(start, end, json) => {
                        let path = self.db.export(id, start, end, json)?;
                        self.send(Update::Note(format!(
                            "{} · {}",
                            tr(self.en(), "已导出", "Exported"),
                            path.display()
                        )));
                    }
                    Request::Write(a) => {
                        ensure!(
                            a.key == *id && !self.offline && self.previous.is_some(),
                            "Preview invalidated"
                        );
                        let label = a.action.label(facts, self.en());
                        let epoch = &self.epoch;
                        let result = self
                            .connection
                            .as_mut()
                            .ok_or_else(|| anyhow!("No connection"))?
                            .apply(id, facts, &a.before, &a.action, || {
                                epoch.load(Ordering::SeqCst) == a.epoch
                            })?;
                        let msg = format!("{} · {}", label, result.outcome.label(self.en()));
                        self.notice(&msg);
                        if let Some(after) = result.after {
                            self.record(after)?
                        } else {
                            self.fail("读回失败 / Refresh failed".into())
                        }
                        self.send(Update::Applied(
                            Box::new(result.before),
                            result.outcome,
                            msg,
                        ));
                    }
                    _ => unreachable!(),
                }
            }
        }
        Ok(())
    }
}

impl Service {
    fn account<'a>(&self, key: &'a str) -> Result<&'a str> {
        if key.is_empty() {
            return Ok("");
        }
        let p = self
            .book
            .devices
            .get(key)
            .ok_or_else(|| anyhow!("Unknown profile"))?;
        Ok(if p.legacy { "" } else { key })
    }

    fn save_book(&mut self, book: Book) -> Result<()> {
        let lock = std::fs::File::options()
            .create(true)
            .append(true)
            .open(self.db.dir.join("devices.lock"))?;
        lock.try_lock()
            .map_err(|_| anyhow!("正在保存设备配置 / Settings busy"))?;
        ensure!(
            Book::load(&self.db.dir)? == self.book,
            "配置已被其他实例修改，请重启 / Settings changed, restart required"
        );
        book.save(&self.db.dir)?;
        self.book = book;
        self.send(Update::Book(self.book.clone()));
        Ok(())
    }

    fn connect(&mut self, raw: Zeroizing<String>, expected: Option<&str>) -> Result<()> {
        // Verify the complete candidate before replacing a working connection.
        let mut client = Connection::new(&raw)?;
        let (key, facts, info) = client.identify()?;
        ensure!(
            expected.is_none_or(|id| id == key),
            "设备身份不匹配 / Device mismatch"
        );
        let first = client.sample(&facts, true)?;
        let mut book = self.book.clone();
        let legacy = expected.is_some() && self.account(&key)?.is_empty();
        if expected.is_none() {
            credential(&key)?
                .set_password(raw.trim())
                .map_err(|_| anyhow!("凭据保存失败 / Could not store credential"))?;
        }
        book.bind(&key, &facts, legacy);
        self.save_book(book)?;
        self.connection = Some(client);
        self.send(Update::Configured(true));
        self.previous = None;
        self.offline = false;
        self.db.gap();
        self.engine = Engine::default();
        self.device(key, facts, info);
        self.last_extended = first.time;
        self.record(first)?;
        self.send(Update::Note(
            tr(self.en(), "已验证并连接", "Verified and connected").into(),
        ));
        Ok(())
    }

    fn run_scene(&mut self, job: Run) -> Result<()> {
        let (id, f) = self.identity.clone().ok_or_else(|| anyhow!("No device"))?;
        ensure!(
            job.key == id && self.book.active == id && !self.offline && self.previous.is_some(),
            "Preview invalidated"
        );
        let client = self
            .connection
            .as_ref()
            .ok_or_else(|| anyhow!("Not connected"))?;
        job.scene.validate(&f, &client.tools)?;
        let en = self.en();
        let source = if job.automatic {
            tr(en, "自动执行", "Automatic")
        } else {
            tr(en, "手动执行", "Manual")
        };
        let label = format!("{source} · {}", job.scene.name);
        // Never begin a scene if even its initial audit entry cannot be saved.
        self.db.event(&id, now(), &label)?;
        let steps = &job.scene.steps;
        let mut previous = job.before;
        let mut baseline = None;
        self.engine.gap();
        for (i, a) in steps.iter().enumerate() {
            if job.automatic {
                ensure!(
                    Book::load(&self.db.dir)? == self.book,
                    "设备配置已变更，已停止 / Profile changed"
                );
            }
            let prefix = format!("{label} · {}/{} · {}", i + 1, steps.len(), a.label(&f, en));
            let result = self
                .connection
                .as_mut()
                .unwrap()
                .apply(&id, &f, &previous, a, || {
                    self.epoch.load(Ordering::SeqCst) == job.epoch
                });
            let (outcome, msg, after) = match result {
                Ok(r) => {
                    baseline.get_or_insert(r.before);
                    (Some(r.outcome), r.outcome.label(en).to_owned(), r.after)
                }
                Err(e) => (None, e.to_string(), None),
            };
            let msg = format!("{prefix} · {msg}");
            let logged = self.db.event(&id, now(), &msg).is_ok();
            let load_changed = i + 1 < steps.len()
                && after.as_ref().is_some_and(|s| {
                    previous
                        .ports
                        .iter()
                        .zip(&s.ports)
                        .any(|(p, q)| !p.same_load(q))
                });
            let success = !load_changed
                && matches!(outcome, Some(Outcome::Verified | Outcome::Accepted))
                && after.is_some()
                && logged;
            if let Some(s) = after {
                self.record(s.clone())?;
                previous = s;
            } else if outcome.is_some() {
                self.fail("读回失败 / Refresh failed".into());
            }
            if !success {
                // A write may already have taken effect. Only offer never-sent steps.
                let start = if outcome.is_none() { i } else { i + 1 };
                let remaining = (start < steps.len()).then(|| Scene {
                    name: job.scene.name.clone(),
                    steps: steps[start..].to_vec(),
                });
                let warning = if load_changed {
                    tr(
                        en,
                        "负载已变化，停止后续步骤",
                        "Load changed, remaining steps stopped",
                    )
                } else if !logged {
                    tr(en, "日志写入失败", "Audit failed")
                } else {
                    tr(
                        en,
                        "已停止，核对结果后再操作",
                        "Stopped. Check the device before continuing",
                    )
                };
                let stopped = format!("{msg} · {warning}");
                self.notice(&stopped);
                self.send(Update::Stopped(stopped, remaining));
                return Ok(());
            }
        }
        let msg = format!(
            "{label} · {} / {} · {}",
            steps.len(),
            steps.len(),
            tr(
                en,
                "已处理，请查看逐步结果",
                "Processed. Check step results"
            )
        );
        self.notice(&msg);
        self.send(Update::Applied(
            Box::new(baseline.unwrap()),
            Outcome::Accepted,
            msg,
        ));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::mock_tests::server;
    #[test]
    fn stopped_scene_does_not_resend_unknown_step() -> Result<()> {
        let (mut client, state) = server();
        let (key, facts, _) = client.identify()?;
        let before = client.sample(&facts, true)?;
        let (out, rx) = async_channel::unbounded();
        let dir = tempfile::tempdir()?;
        let mut book = Book::default();
        book.bind(&key, &facts, false);
        let mut service = Service {
            book,
            engine: Engine::default(),
            db: History::from_db(rusqlite::Connection::open_in_memory()?, dir.path().into())?,
            out,
            epoch: Arc::new(AtomicU64::new(1)),
            connection: Some(client),
            identity: Some((key.clone(), facts)),
            previous: Some(before.clone()),
            prefs: Preferences::default(),
            detector: Detector::default(),
            offline: false,
            last_extended: 0,
            last_identity: 0,
        };
        service.book.save(dir.path())?;
        let mut concurrent = service.book.clone();
        concurrent.devices.get_mut(&key).unwrap().name = "Second instance".into();
        concurrent.save(dir.path())?;
        assert!(service.save_book(service.book.clone()).is_err());
        assert_eq!(
            Book::load(dir.path())?.devices[&key].name,
            "Second instance"
        );
        let scene = Scene {
            name: "Night".into(),
            steps: vec![Action::Brightness("低".into()), Action::Temperature(1)],
        };
        let run = |epoch, scene| Run {
            key: key.clone(),
            before: before.clone(),
            scene,
            epoch,
            automatic: false,
        };
        service.run_scene(run(0, scene.clone()))?;
        assert!(state.lock().unwrap().writes.is_empty());
        while rx.try_recv().is_ok() {}
        state.lock().unwrap().expire_write = true;
        service.run_scene(run(1, scene))?;
        assert_eq!(state.lock().unwrap().writes.len(), 1);
        let remaining = std::iter::from_fn(|| rx.try_recv().ok())
            .find_map(|v| {
                if let Update::Stopped(_, s) = v {
                    s
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(remaining.steps, vec![Action::Temperature(1)]);
        service.run_scene(run(1, remaining))?;
        let guard = state.lock().unwrap();
        assert_eq!(guard.writes.len(), 2);
        assert_eq!(guard.writes[1].0, "set_temperature_mode");
        assert!(service.db.report(&key, now() - 60, now() + 1)?.events.len() >= 6);
        Ok(())
    }
}
