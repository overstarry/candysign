use crate::device::{MAX_AGE, Sample};
use anyhow::Result;
use directories::ProjectDirs;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub english: Option<bool>,
    pub dark: Option<bool>,
    pub notifications: bool,
    pub quiet_nights: bool,
    pub tray_port: Option<usize>,
    pub price: f64,
    pub allocations: std::collections::BTreeMap<String, Vec<u32>>,
}

#[derive(Clone, Default)]
pub struct Stats {
    pub port: usize,
    pub peak: f64,
    pub mean: f64,
    pub wh: f64,
    pub active: i64,
    pub measured: i64,
    pub sessions: i64,
    pub points: Vec<Point>,
}
#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub at: i64,
    pub segment: i64,
    pub watts: f64,
}

#[derive(Default)]
pub struct Report {
    pub from: i64,
    pub until: i64,
    pub rows: Vec<Stats>,
    pub previous: Vec<Stats>,
    pub sessions: Vec<(usize, i64, i64, f64, f64)>,
    pub events: Vec<(i64, String)>,
}

pub struct History {
    db: Connection,
    pub dir: PathBuf,
    last: Option<(String, Sample)>,
    segments: Vec<i64>,
}

impl History {
    fn directory() -> Result<PathBuf> {
        let base = ProjectDirs::from("com", "CandySign", "CandySign")
            .ok_or_else(|| anyhow::anyhow!("Data directory unavailable"))?;
        Ok(base.data_local_dir().to_owned())
    }
    pub fn open() -> Result<Self> {
        let dir = Self::directory()?;
        fs::create_dir_all(&dir)?;
        Self::from_db(
            Connection::open(dir.join("history.sqlite3"))?,
            dir.to_owned(),
        )
    }
    pub(crate) fn from_db(db: Connection, dir: PathBuf) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(3))?;
        db.execute_batch("PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY, preferences TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS last_device(id INTEGER PRIMARY KEY, device TEXT, facts TEXT);
        CREATE TABLE IF NOT EXISTS samples(
          device TEXT NOT NULL, port INTEGER NOT NULL, ts INTEGER NOT NULL, segment INTEGER NOT NULL,
          connected INTEGER NOT NULL, charging INTEGER NOT NULL, mv REAL NOT NULL, ma REAL NOT NULL,
          watts REAL NOT NULL, protocol TEXT, temperature TEXT, wh REAL NOT NULL, elapsed INTEGER NOT NULL,
          session_mwh REAL, PRIMARY KEY(device,port,ts)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS events(device TEXT NOT NULL, ts INTEGER NOT NULL, message TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS events_idx ON events(device, ts);
        CREATE INDEX IF NOT EXISTS samples_period ON samples(device, ts);")?;
        Ok(Self {
            db,
            dir,
            last: None,
            segments: Vec::new(),
        })
    }

    pub fn remember(&self, key: &str, facts: &crate::device::Facts) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO last_device VALUES(1,?,?)",
            params![key, serde_json::to_string(facts)?],
        )?;
        Ok(())
    }
    pub fn last_device(&self) -> Result<Option<(String, crate::device::Facts)>> {
        let row: Option<(String, String)> = self
            .db
            .query_row("SELECT device,facts FROM last_device WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        row.map(|(key, v)| {
            let mut facts: crate::device::Facts = serde_json::from_str(&v)?;
            facts.validate()?;
            Ok((key, facts))
        })
        .transpose()
    }
    pub fn prefs(&self) -> Result<Preferences> {
        let v: Option<String> = self
            .db
            .query_row("SELECT preferences FROM settings WHERE id=1", [], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(match v {
            None => Preferences::default(),
            Some(v) => serde_json::from_str(&v)?,
        })
    }
    pub fn save(&self, p: &Preferences) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO settings VALUES(1,?)",
            [serde_json::to_string(p)?],
        )?;
        Ok(())
    }
    pub fn gap(&mut self) {
        self.last = None
    }
    pub fn event(&self, key: &str, at: i64, msg: &str) -> Result<()> {
        self.db
            .execute("INSERT INTO events VALUES(?,?,?)", params![key, at, msg])?;
        Ok(())
    }
    pub fn append(&mut self, key: &str, s: &Sample) -> Result<()> {
        let tx = self.db.transaction()?;
        let mut segments = Vec::new();
        for (i, p) in s.ports.iter().enumerate() {
            let mut segment = s.time;
            let (mut wh, mut elapsed) = (0., 0);
            if let Some((last_key, prev)) = &self.last
                && last_key == key
                && let Some(old) = prev.ports.get(i)
                && old.same_load(p)
                && (1..MAX_AGE).contains(&(s.time - prev.time))
            {
                segment = self.segments[i];
                elapsed = s.time - prev.time;
                wh = (p.watts() + old.watts()) * 0.5 * elapsed as f64 / 3600.;
            }
            segments.push(segment);
            tx.execute(
                "INSERT OR IGNORE INTO samples VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    key,
                    p.port,
                    s.time,
                    segment,
                    p.connected,
                    p.charging,
                    p.vout_mv,
                    p.iout_ma,
                    p.watts(),
                    p.fc_protocol,
                    p.die_temperature,
                    wh,
                    elapsed,
                    p.session_charge_mwh
                ],
            )?;
        }
        tx.commit()?;
        self.segments = segments;
        self.last = Some((key.into(), s.clone()));
        Ok(())
    }
    fn stats(&self, key: &str, start: i64, end: i64, charts: bool) -> Result<Vec<Stats>> {
        let mut q = self.db.prepare(
            "SELECT port,max(watts),avg(watts),
             sum(CASE WHEN ts-elapsed>=?2 THEN wh ELSE 0 END),
             sum(CASE WHEN charging AND ts-elapsed>=?2 THEN elapsed ELSE 0 END),
             sum(CASE WHEN ts-elapsed>=?2 THEN elapsed ELSE 0 END),
             count(distinct CASE WHEN connected THEN segment END)
             FROM samples WHERE device=?1 AND ts>=?2 AND ts<?3 GROUP BY port ORDER BY port",
        )?;
        let mut rows = q
            .query_map(params![key, start, end], |r| {
                Ok(Stats {
                    port: r.get(0)?,
                    peak: r.get(1)?,
                    mean: r.get(2)?,
                    wh: r.get(3)?,
                    active: r.get(4)?,
                    measured: r.get(5)?,
                    sessions: r.get(6)?,
                    points: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if charts {
            let mut query=self.db.prepare("SELECT min(ts), segment, avg(watts) FROM samples WHERE device=?1 AND port=?2 AND ts>=?3 AND ts<?4 GROUP BY segment, (ts-?3)/?5 ORDER BY min(ts)")?;
            for row in &mut rows {
                row.points = query
                    .query_map(
                        params![key, row.port, start, end, ((end - start) / 480).max(1)],
                        |r| {
                            Ok(Point {
                                at: r.get(0)?,
                                segment: r.get(1)?,
                                watts: r.get(2)?,
                            })
                        },
                    )?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
            }
        }
        Ok(rows)
    }
    pub fn report(&self, key: &str, start: i64, end: i64) -> Result<Report> {
        let rows = self.stats(key, start, end, true)?;
        let previous = self.stats(key, start - (end - start), start, false)?;
        let mut sessions=self.db.prepare("SELECT port,min(ts),max(ts),max(watts),sum(CASE WHEN ts-elapsed>=?2 THEN wh ELSE 0 END) FROM samples
            WHERE device=?1 AND ts>=?2 AND ts<?3 AND connected GROUP BY port,segment ORDER BY max(ts) DESC LIMIT 40")?;
        let sessions = sessions
            .query_map(params![key, start, end], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut events=self.db.prepare("SELECT ts,message FROM events WHERE device=? AND ts>=? AND ts<? ORDER BY ts DESC,rowid DESC LIMIT 80")?;
        let events = events
            .query_map(params![key, start, end], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Report {
            from: start,
            until: end,
            rows,
            previous,
            sessions,
            events,
        })
    }
    pub fn export(&self, key: &str, start: i64, end: i64, json: bool) -> Result<PathBuf> {
        let out = self.dir.join("exports");
        fs::create_dir_all(&out)?;
        let path = out.join(format!(
            "charging-{}.{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S-%f"),
            if json { "json" } else { "csv" }
        ));
        export_file(&self.db, &path, key, start, end, json)?;
        Ok(path)
    }
}

#[derive(Serialize)]
struct Record {
    port: usize,
    unix_seconds: i64,
    segment: i64,
    connected: bool,
    charging: bool,
    voltage_mv: f64,
    current_ma: f64,
    power_w: f64,
    protocol: Option<String>,
    temperature: Option<String>,
    interval_wh: f64,
    interval_seconds: i64,
    session_mwh: Option<f64>,
}

fn csv_text(value: &mut Option<String>) {
    if let Some(s) = value
        && s.trim_start().starts_with(['=', '+', '-', '@'])
    {
        s.insert(0, '\'');
    }
}

fn export_file(
    db: &Connection,
    path: &Path,
    key: &str,
    start: i64,
    end: i64,
    json: bool,
) -> Result<()> {
    let mut stmt=db.prepare("SELECT port,ts,segment,connected,charging,mv,ma,watts,protocol,temperature,
        CASE WHEN ts-elapsed>=?2 THEN wh ELSE 0 END, CASE WHEN ts-elapsed>=?2 THEN elapsed ELSE 0 END,session_mwh
        FROM samples WHERE device=?1 AND ts>=?2 AND ts<?3 ORDER BY ts,port")?;
    let rows = stmt.query_map(params![key, start, end], |r| {
        Ok(Record {
            port: r.get(0)?,
            unix_seconds: r.get(1)?,
            segment: r.get(2)?,
            connected: r.get(3)?,
            charging: r.get(4)?,
            voltage_mv: r.get(5)?,
            current_ma: r.get(6)?,
            power_w: r.get(7)?,
            protocol: r.get(8)?,
            temperature: r.get(9)?,
            interval_wh: r.get(10)?,
            interval_seconds: r.get(11)?,
            session_mwh: r.get(12)?,
        })
    })?;
    let file = fs::File::create_new(path)?;
    if json {
        let mut output = std::io::BufWriter::new(file);
        output.write_all(b"[")?;
        for (index, row) in rows.enumerate() {
            if index > 0 {
                output.write_all(b",")?
            }
            serde_json::to_writer(&mut output, &row?)?;
        }
        output.write_all(b"]")?;
        output.flush()?;
    } else {
        let mut writer = csv::Writer::from_writer(file);
        for row in rows {
            let mut record = row?;
            csv_text(&mut record.protocol);
            csv_text(&mut record.temperature);
            writer.serialize(record)?;
        }
        writer.flush()?;
    }
    Ok(())
}

pub fn shortcut(power_only: bool) -> Result<()> {
    let dir = History::directory()?;
    let db = Connection::open_with_flags(
        dir.join("history.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|_| anyhow::anyhow!("暂无本机读数 / No local readings"))?;
    let book = crate::automation::Book::load(&dir)?;
    let data = latest(&db, &book.active, crate::mcp::now())?;
    if power_only {
        anyhow::ensure!(data["fresh"] == true, "读数已过期 / Stale sample");
        println!("{}", data["watts"]);
    } else {
        println!("{data}");
    }
    Ok(())
}
fn latest(db: &Connection, active: &str, now: i64) -> Result<serde_json::Value> {
    let (key, facts): (String, String) =
        db.query_row("SELECT device,facts FROM last_device WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    anyhow::ensure!(active.is_empty() || key == active, "Profile changed");
    let mut facts: crate::device::Facts = serde_json::from_str(&facts)?;
    facts.validate()?;
    let mut query=db.prepare("SELECT port,ts,connected,charging,watts FROM samples WHERE device=?1 AND ts=(SELECT max(ts) FROM samples WHERE device=?1) ORDER BY port")?;
    let mut rows = query.query([key])?;
    let mut time = 0;
    let mut total = 0.;
    let mut ports = vec![];
    for spec in facts.ports {
        let row = rows
            .next()?
            .ok_or_else(|| anyhow::anyhow!("No complete sample"))?;
        anyhow::ensure!(row.get::<_, usize>(0)? == spec.index, "Port map changed");
        time = row.get(1)?;
        let watts: f64 = row.get(4)?;
        total += watts;
        ports.push(serde_json::json!({"port":spec.name,"connected":row.get::<_,bool>(2)?,"charging":row.get::<_,bool>(3)?,"watts":watts}));
    }
    anyhow::ensure!(rows.next()?.is_none(), "Port map changed");
    Ok(
        serde_json::json!({"model":facts.product_family,"unix_seconds":time,"fresh":(0..MAX_AGE).contains(&(now-time)),"watts":total,"ports":ports}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Port;
    #[test]
    fn gaps_and_restarts_do_not_create_energy() -> Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "candysign-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&dir)?;
        let open = || History::from_db(Connection::open(dir.join("test.db"))?, dir.clone());
        let mut h = open()?;
        let mut s = Sample {
            time: 100,
            ports: vec![Port {
                port: 1,
                connected: true,
                charging: true,
                vout_mv: 20000.,
                iout_ma: 3000.,
                fc_protocol: Some("=test".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        for t in [100, 130, 300, 330] {
            s.time = t;
            h.append("one", &s)?
        }
        h.gap();
        s.time = 345;
        h.append("one", &s)?;
        drop(h);
        let mut h = open()?;
        s.time = 360;
        h.append("one", &s)?;
        let report = h.report("one", 0, 400)?;
        assert_eq!(report.rows[0].wh, 1.);
        assert_eq!(report.rows[0].measured, 60);
        assert_eq!(report.sessions.len(), 4);
        assert!(h.report("two", 0, 400)?.rows.is_empty());
        s.time = 375;
        h.append("two", &s)?;
        assert_eq!(h.report("two", 0, 400)?.rows[0].wh, 0.);
        assert_eq!(h.report("one", 115, 140)?.rows[0].wh, 0.);
        let data: serde_json::Value =
            serde_json::from_reader(fs::File::open(h.export("one", 0, 400, true)?)?)?;
        assert_eq!(data.as_array().unwrap().len(), 6);
        assert!(fs::read_to_string(h.export("one", 0, 400, false)?)?.contains("'=test"));
        drop(h);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn shortcuts_read_only_active_complete_samples() -> Result<()> {
        use crate::device::{Facts, Spec};
        let mut h = History::from_db(Connection::open_in_memory()?, PathBuf::new())?;
        let f = Facts {
            friendly_name_en: "Private alias".into(),
            friendly_name_zh: None,
            product_family: "CP-02S".into(),
            ports: vec![Spec {
                index: 1,
                name: "A".into(),
                power: 60,
            }],
            max_power_budget: 160,
        };
        h.remember("secret-key", &f)?;
        h.append(
            "secret-key",
            &Sample {
                time: 80,
                ports: vec![Port {
                    port: 1,
                    charging: true,
                    connected: true,
                    vout_mv: 9000.,
                    iout_ma: 2000.,
                    ..Default::default()
                }],
                ..Default::default()
            },
        )?;
        let data = latest(&h.db, "secret-key", 82)?;
        assert_eq!(data["watts"], 18.);
        assert_eq!(data["fresh"], true);
        assert!(!data.to_string().contains("secret-key"));
        assert!(!data.to_string().contains("Private"));
        assert_eq!(latest(&h.db, "secret-key", 155)?["fresh"], false);
        assert!(latest(&h.db, "other", 80).is_err());
        Ok(())
    }
}
