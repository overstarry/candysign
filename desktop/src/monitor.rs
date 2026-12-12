use crate::{
    Desktop, Reading,
    automation::{Book, Profile, Rule, Scene},
    device::{Facts, Info, MemorySample, Sample, tr},
    history::{Point, Preferences, Report},
    mcp::{Outcome, now},
    service::{Request, Run, Update, Worker},
};
use gpui_kit::{
    App, Context, Entity,
    component::{Theme, ThemeMode},
};
use std::{collections::BTreeSet, time::Duration};

#[derive(Default)]
pub struct Monitor {
    pub feed: crate::integrations::Feed,
    pub book: Book,
    pub suggestion: Option<Scene>,
    pub remaining: Option<Scene>,
    pub armed: Option<(usize, Rule)>,
    pub worker: Option<Worker>,
    pub configured: bool,
    pub key: String,
    pub facts: Option<Facts>,
    pub tools: BTreeSet<String>,
    pub info: Info,
    pub snapshot: Option<Sample>,
    pub recent: Vec<Vec<Point>>,
    pub report: Option<Report>,
    pub memory: Option<(usize, Vec<MemorySample>)>,
    pub prefs: Preferences,
    pub note: String,
    pub failure: String,
    pub pending: usize,
    pub asleep: bool,
    pub recording: Option<(i64, i64)>,
    pub last_recording: Option<(i64, i64)>,
    pub comparison: Option<(Sample, i64, Option<Sample>)>,
    last_attempt: i64,
    needs_wake: bool,
    gap_next: bool,
}
impl Monitor {
    pub fn profile(&self) -> Option<&Profile> {
        self.book.devices.get(&self.key)
    }
    pub fn port_name(&self, f: &Facts, i: usize) -> String {
        self.profile()
            .map_or_else(|| f.ports[i].name.clone(), |p| p.port_name(f, i))
    }
    pub fn disarm(&mut self) {
        self.armed = None;
        if let Some(w) = &self.worker {
            w.invalidate();
        }
    }
    fn trigger(&mut self, key: String, i: usize, rule: Rule, en: bool) {
        if key != self.key || !self.online() || !rule.enabled {
            return;
        }
        let Some(scene) = rule.scene.clone() else {
            self.note = rule.trigger.label(self.facts.as_ref().unwrap(), en);
            return;
        };
        if self.pending == 1
            && self
                .armed
                .as_ref()
                .is_some_and(|(n, r)| *n == i && *r == rule)
        {
            self.submit(Request::Scene(Box::new(Run {
                key,
                scene,
                epoch: self.epoch(),
                before: self.snapshot.clone().unwrap(),
                automatic: true,
            })));
        } else {
            self.note = format!("{} · {}", tr(en, "场景建议", "Suggested scene"), scene.name);
            self.suggestion = Some(scene);
        }
    }
    pub fn submit(&mut self, r: Request) {
        if let Some(w) = &self.worker
            && w.send(r)
        {
            self.pending += 1;
        } else {
            self.note = "后台服务不可用 / Background service unavailable".into();
        }
    }
    pub fn online(&self) -> bool {
        self.configured
            && !self.asleep
            && !self.needs_wake
            && self.failure.is_empty()
            && self.snapshot.as_ref().is_some_and(|s| s.valid(now()))
    }
    pub fn epoch(&self) -> u64 {
        self.worker.as_ref().map_or(0, Worker::generation)
    }
    pub fn invalidate(&mut self) {
        self.disarm();
        self.gap_next = true;
    }
    pub fn stop_recording(&mut self, until: i64) {
        if let Some((start, end)) = self.recording.take() {
            let until = until.min(end).max(start + 1);
            self.last_recording = Some((start, until));
            self.note = "录制结束 · Recording complete".into();
            self.submit(Request::Report(start, until));
        }
    }
    fn add(&mut self, s: Sample) {
        self.failure.clear();
        if let Some((_, due, after)) = &mut self.comparison
            && s.time >= *due
            && after.is_none()
        {
            *after = Some(s.clone());
        }
        self.recent.resize_with(s.ports.len(), Vec::new);
        for (i, p) in s.ports.iter().enumerate() {
            let points = &mut self.recent[i];
            points.retain(|x| x.at >= s.time - 3600 && x.at < s.time);
            let segment = points
                .last()
                .filter(|_| {
                    !self.gap_next
                        && self
                            .snapshot
                            .as_ref()
                            .is_some_and(|old| old.valid(s.time) && old.ports[i].same_load(p))
                })
                .map_or(s.time, |v| v.segment);
            points.push(Point {
                at: s.time,
                segment,
                watts: p.watts(),
            });
        }
        self.gap_next = false;
        self.snapshot = Some(s);
    }
}
impl Desktop {
    pub fn save_prefs(&mut self) {
        if self.demo {
            return;
        }
        self.live.prefs.english = self.language;
        self.live.prefs.dark = self.appearance.map(|a| a == ThemeMode::Dark);
        self.live.submit(Request::Save(self.live.prefs.clone()));
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.demo {
            self.refresh_demo(cx);
            return;
        }
        if self.live.pending == 0 && !self.live.asleep && self.live.configured {
            self.live.last_attempt = now();
            self.live.submit(Request::Refresh(true));
        } else if !self.live.configured {
            let entity = cx.entity();
            cx.defer(move |cx| {
                let _ = Self::show_settings(&entity, cx);
            });
        }
        cx.notify()
    }

    fn receive(&mut self, m: Update, cx: &mut Context<Self>) {
        let en = self.is_english();
        let l = &mut self.live;
        match m {
            Update::Book(book) => {
                l.disarm();
                l.book = book;
                l.suggestion = None;
            }
            Update::Triggered(key, i, r) => l.trigger(key, i, r, en),
            Update::Stopped(msg, remaining) => {
                l.disarm();
                l.note = msg;
                l.remaining = remaining;
            }
            Update::Configured(b) => l.configured = b,
            Update::Preferences(p) => {
                self.language = p.english;
                self.appearance = p.dark.map(|dark| {
                    if dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    }
                });
                if let Some(mode) = self.appearance {
                    Theme::change(mode, None, cx)
                }
                l.prefs = p;
            }
            Update::Device(key, facts, info, tools) => {
                if key != l.key || l.facts.as_ref() != Some(&facts) {
                    l.feed.stop();
                    l.invalidate();
                    l.key = key;
                    l.snapshot = None;
                    l.remaining = None;
                    l.suggestion = None;
                    l.report = None;
                    l.recent.clear();
                    l.memory = None;
                    l.comparison = None;
                    l.recording = None;
                    l.last_recording = None;
                    self.selected_port = None;
                }
                l.facts = Some(facts);
                l.info = info;
                l.tools = tools;
            }
            Update::Sample(s) => {
                if !l.asleep && !l.needs_wake {
                    l.last_attempt = s.time;
                    l.add(*s);
                    self.status = Reading::Current;
                }
            }
            Update::Offline(msg) => {
                l.invalidate();
                l.last_attempt = now();
                l.failure = msg;
                self.status = Reading::Offline;
            }
            Update::Report(r) => l.report = Some(r),
            Update::Memory(port, points) => l.memory = Some((port, points)),
            Update::Note(s) => l.note = s,
            Update::Applied(before, outcome, message) => {
                if matches!(
                    outcome,
                    Outcome::Verified | Outcome::Accepted | Outcome::Unverified
                ) {
                    l.comparison = Some((*before, now() + 180, None));
                }
                l.note = message;
            }
            Update::Done => {
                l.pending = l.pending.saturating_sub(1);
            }
        }
        if !l.online() && self.status == Reading::Current {
            self.status = Reading::Stale
        }
        if !l.configured && l.pending == 0 && l.note.is_empty() {
            l.note = tr(
                en,
                "请在连接设置中添加 MCP 地址",
                "Add an MCP address in settings",
            )
            .into();
        }
        self.notify_status(cx);
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.live.feed.update() {
            cx.notify();
        }
        let l = &mut self.live;
        if l.asleep {
            return;
        }
        let t = now();
        if self.status == Reading::Current && !l.online() {
            l.invalidate();
            self.status = Reading::Stale;
            self.notify_status(cx);
        }
        let l = &mut self.live;
        if l.pending > 0 || !l.configured {
            return;
        }
        if l.needs_wake {
            l.needs_wake = false;
            l.submit(Request::Wake);
        } else if l.recording.is_some_and(|(_, end)| t >= end) {
            l.stop_recording(t);
        } else {
            let visible = self.widget.is_some_and(|h| cx.windows().contains(&h))
                || self.settings.is_some_and(|h| cx.windows().contains(&h))
                || self.panel.is_some_and(|(h, _)| cx.windows().contains(&h));
            let interval = if l.recording.is_some() {
                30
            } else if visible && l.failure.is_empty() {
                10
            } else {
                30
            };
            let due = l.comparison.as_ref().is_some_and(|(_, due, after)| {
                after.is_none() && t >= *due && l.last_attempt < *due
            });
            if !due && (0..interval).contains(&(t - l.last_attempt)) {
                return;
            }
            l.submit(Request::Refresh(false));
        }
        l.last_attempt = t;
        cx.notify()
    }

    pub fn monitor(desktop: &Entity<Self>, cx: &mut App) {
        let (worker, events) = Worker::start();
        desktop.update(cx, |d, _| {
            d.live.worker = Some(worker);
            d.live.pending = 1;
        });
        let target = desktop.clone();
        cx.spawn(async move |cx| {
            while let Ok(msg) = events.recv().await {
                target.update(cx, |d, cx| d.receive(msg, cx));
            }
        })
        .detach();
        let target = desktop.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                target.update(cx, |d, cx| d.tick(cx));
            }
        })
        .detach();
        for sleep in [true, false] {
            let target = desktop.clone();
            let callback = move |cx: &mut App| {
                target.update(cx, |d, cx| {
                    d.live.invalidate();
                    d.live.asleep = sleep;
                    d.live.feed.stop();
                    d.live.needs_wake = true;
                    d.status = Reading::Stale;
                    d.notify_status(cx)
                });
            };
            if sleep {
                cx.on_system_sleep(callback)
            } else {
                cx.on_system_wake(callback)
            }
            .detach();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Port;

    #[test]
    fn only_a_matching_session_grant_can_queue_a_scene() {
        use crate::{automation::Trigger, device::Action};
        let (worker, rx) = Worker::isolated();
        let mut m = Monitor {
            worker: Some(worker),
            configured: true,
            key: "one".into(),
            pending: 1,
            ..Default::default()
        };
        m.add(Sample {
            time: now(),
            ..Default::default()
        });
        let rule = Rule {
            trigger: Trigger::Daily(720),
            enabled: true,
            scene: Some(Scene {
                name: "Desk".into(),
                steps: vec![Action::Temperature(1)],
            }),
        };
        m.trigger("one".into(), 0, rule.clone(), true);
        assert_eq!(m.suggestion, rule.scene);
        assert!(rx.try_recv().is_err());
        m.armed = Some((0, rule.clone()));
        m.trigger("two".into(), 0, rule.clone(), true);
        m.trigger("one".into(), 1, rule.clone(), true);
        assert!(rx.try_recv().is_err());
        m.trigger("one".into(), 0, rule.clone(), true);
        let Request::Scene(job) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert!(job.automatic);
        assert_eq!(job.epoch, m.epoch());
        m.invalidate();
        assert_ne!(job.epoch, m.epoch());
        m.pending = 1;
        m.trigger("one".into(), 0, rule, true);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn only_contiguous_readings_share_a_curve() {
        let mut m = Monitor {
            configured: true,
            ..Default::default()
        };
        let start = now() - 30;
        let reading = |offset, id| Sample {
            time: start + offset,
            ports: vec![Port {
                port: 1,
                connected: true,
                session_id: Some(id),
                ..Default::default()
            }],
            ..Default::default()
        };
        m.add(reading(0, 1));
        m.add(reading(10, 1));
        assert!(m.online());
        m.asleep = true;
        m.invalidate();
        assert!(!m.online());
        m.asleep = false;
        m.needs_wake = true;
        assert!(!m.online());
        m.needs_wake = false;
        m.add(reading(20, 1));
        m.add(reading(30, 2));
        m.add(reading(120, 2));
        let segments: Vec<_> = m.recent[0].iter().map(|p| p.segment - start).collect();
        assert_eq!(segments, [0, 0, 20, 30, 120]);
    }
}
