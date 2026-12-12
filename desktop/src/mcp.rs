use crate::device::*;
use anyhow::{Result, anyhow, bail, ensure};
use reqwest::{
    Url,
    blocking::{Client, Response},
    redirect::Policy,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader, Read},
    time::Duration,
};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Outcome {
    Verified,
    Accepted,
    Unverified,
    Rejected,
    Unknown,
}

pub struct WriteResult {
    pub outcome: Outcome,
    pub before: Sample,
    pub after: Option<Sample>,
}

fn write_acknowledged(v: &Value) -> Option<bool> {
    if v["isError"] == true {
        return Some(false);
    }
    if let Some(ok) = v["structuredContent"]["success"].as_bool() {
        return Some(ok);
    }
    for item in v["content"].as_array().into_iter().flatten() {
        if let Some(text) = item["text"].as_str()
            && let Ok(body) = serde_json::from_str::<Value>(text)
            && let Some(ok) = body["success"].as_bool()
        {
            return Some(ok);
        }
    }
    (v["isError"] == false
        || v["structuredContent"]
            .as_object()
            .is_some_and(|m| !m.is_empty())
        || v["content"]
            .as_array()
            .is_some_and(|items| !items.is_empty()))
    .then_some(true)
}

impl Outcome {
    pub fn label(self, en: bool) -> &'static str {
        match self {
            Self::Rejected => tr(en, "设备拒绝", "Rejected"),
            Self::Unknown => tr(
                en,
                "结果未知，请核对，未重发",
                "Unknown result, not retried",
            ),
            Self::Verified => tr(en, "已读回确认", "Verified"),
            Self::Unverified => tr(en, "读回未确认", "Unverified"),
            Self::Accepted => tr(
                en,
                "已受理，无法直接读回",
                "Accepted, not directly verifiable",
            ),
        }
    }
}

pub struct Connection {
    client: Client,
    url: Url,
    version: String,
    session: Option<String>,
    initialized: bool,
    next_id: u64,
    pub tools: BTreeSet<String>,
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn endpoint(input: &str) -> Result<Url> {
    let url = Url::parse(input.trim()).map_err(|_| anyhow!("Invalid MCP address"))?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "Use an HTTPS MCP address without user info or fragment"
    );
    Ok(url)
}

fn parse<T: DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| anyhow!("Unexpected device response"))
}

fn tool_data(result: Value) -> Result<Value> {
    ensure!(
        !result["isError"].as_bool().unwrap_or(false),
        "Device rejected request"
    );
    if result["structuredContent"].is_object() {
        return Ok(result["structuredContent"].clone());
    }
    result["content"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find_map(|i| serde_json::from_str(i["text"].as_str()?).ok())
        })
        .ok_or_else(|| anyhow!("Missing tool response"))
}

fn decode(input: impl Read, sse: bool, id: u64) -> Result<Value> {
    let mut reader = BufReader::new(input.take(2_000_001));
    if !sse {
        let v: Value =
            serde_json::from_reader(reader).map_err(|_| anyhow!("Invalid JSON response"))?;
        ensure!(v["id"] == id, "Unexpected request ID");
        return Ok(v);
    }
    let mut event = String::new();
    for line in (&mut reader).lines() {
        let line = line.map_err(|_| anyhow!("Event stream interrupted"))?;
        if line.is_empty() {
            if let Ok(v) = serde_json::from_str::<Value>(&event)
                && v["id"] == id
            {
                return Ok(v);
            }
            event.clear();
        } else if let Some(data) = line.strip_prefix("data:") {
            event.push_str(data.trim_start());
            event.push('\n');
        }
    }
    bail!("No matching MCP event")
}

impl Connection {
    pub fn new(input: &str) -> Result<Self> {
        let url = endpoint(input)?;
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(5))
            .retry(reqwest::retry::never())
            .build()
            .map_err(|_| anyhow!("Failed to start HTTPS client"))?;
        Ok(Self {
            client,
            url,
            version: "2025-06-18".into(),
            session: None,
            initialized: false,
            next_id: 0,
            tools: BTreeSet::new(),
        })
    }

    fn rpc(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let mut msg = json!({"jsonrpc":"2.0","method":method,"params":params});
        let notification = method == "notifications/initialized";
        if !notification {
            msg["id"] = json!(self.next_id)
        }
        let mut req = self
            .client
            .post(self.url.clone())
            .header("Accept", "application/json, text/event-stream")
            .json(&msg);
        if method != "initialize" {
            req = req.header("MCP-Protocol-Version", &self.version);
            if let Some(s) = &self.session {
                req = req.header("Mcp-Session-Id", s)
            }
        }
        // Never surface transport errors: they can include the full credential URL.
        let res: Response = req.send().map_err(|e| {
            anyhow!(if e.is_timeout() {
                "MCP timeout"
            } else {
                "MCP connection failed"
            })
        })?;
        if res.status().as_u16() == 404 && self.session.is_some() {
            self.initialized = false;
            self.session = None;
        }
        ensure!(
            res.status().is_success(),
            "MCP HTTP {}",
            res.status().as_u16()
        );
        if let Some(s) = res
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
        {
            self.session = Some(s.into())
        }
        if notification {
            return Ok(Value::Null);
        }
        let sse = res
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|s| s.starts_with("text/event-stream"));
        let mut v = decode(res, sse, self.next_id)?;
        ensure!(
            v["jsonrpc"] == "2.0" && v.get("error").is_none() && v.get("result").is_some(),
            "MCP rejected request"
        );
        Ok(v["result"].take())
    }

    fn initialize(&mut self) -> Result<()> {
        if self.initialized {
            return Ok(());
        }
        self.session = None;
        let hello = json!({
            "protocolVersion":"2025-06-18",
            "capabilities":{},
            "clientInfo":{"name":"CandySign","version":env!("CARGO_PKG_VERSION")}
        });
        let reply = self.rpc("initialize", hello)?;
        let version = reply["protocolVersion"].as_str().unwrap_or_default();
        ensure!(
            matches!(
                version,
                "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
            ),
            "Unsupported MCP protocol"
        );
        self.version = version.to_owned();
        self.rpc("notifications/initialized", json!({}))?;
        let mut params = json!({});
        self.tools.clear();
        for _ in 0..16 {
            let page = self.rpc("tools/list", params)?;
            let items = page["tools"]
                .as_array()
                .ok_or_else(|| anyhow!("Tool discovery failed"))?;
            self.tools.extend(
                items
                    .iter()
                    .filter_map(|v| v["name"].as_str().map(String::from)),
            );
            if let Some(c) = page["nextCursor"].as_str() {
                params = json!({"cursor":c});
            } else {
                self.initialized = true;
                return Ok(());
            }
        }
        bail!("Too many tool pages")
    }

    fn call(&mut self, tool: &str, args: Value) -> Result<Value> {
        ensure!(self.tools.contains(tool), "Tool unavailable: {tool}");
        tool_data(self.rpc("tools/call", json!({"name":tool,"arguments":args}))?)
    }

    fn read(&mut self, tool: &str, args: Value) -> Result<Value> {
        ensure!(READS.contains(&tool), "Not a read operation");
        self.initialize()?;
        let result = self.call(tool, args.clone());
        if result.is_err() && !self.initialized {
            self.initialize()?;
            return self.call(tool, args);
        }
        result
    }

    pub fn identify(&mut self) -> Result<(String, Facts, Info)> {
        let mut facts: Facts = parse(self.read("get_machine_facts", json!({}))?)?;
        facts.validate()?;
        let info = self.read("get_device_info", json!({}))?;
        let psn = info
            .get("psn")
            .filter(|v| v.is_number() || v.as_str().is_some_and(|s| !s.is_empty()))
            .ok_or_else(|| anyhow!("Missing device identity"))?;
        let key = format!("{:x}", Sha256::digest(psn.to_string()));
        Ok((key, facts, parse(info)?))
    }

    pub fn sample(&mut self, facts: &Facts, extended: bool) -> Result<Sample> {
        let start = now();
        let mut details = self.read("get_port_details", json!({}))?;
        let mask = self.read("get_charging_status", json!({}))?["status_bitmask"]
            .as_u64()
            .ok_or_else(|| anyhow!("Missing charging status"))?;
        let mut sample = Sample::assemble(facts, parse(details["ports"].take())?, mask, start)?;
        if extended {
            sample.temperature = self
                .read("get_temperature_mode", json!({}))
                .ok()
                .and_then(|v| parse(v["mode"].clone()).ok());
            sample.display = self
                .read("get_display_config", json!({}))
                .ok()
                .and_then(|v| parse(v).ok());
            sample.pd = self.pd().ok();
        }
        ensure!(sample.valid(now()), "Snapshot expired during refresh");
        Ok(sample)
    }

    fn pd(&mut self) -> Result<BTreeMap<usize, Value>> {
        let mut data = self.read("get_port_pd_status", json!({}))?;
        let items: Vec<Value> = parse(data["ports"].take())?;
        items
            .into_iter()
            .map(|v| {
                let index = v["port"]
                    .as_u64()
                    .ok_or_else(|| anyhow!("Missing PD port"))?;
                Ok((index as usize, v))
            })
            .collect()
    }

    pub fn memory(&mut self, port: usize) -> Result<Vec<MemorySample>> {
        let mut d = self.read("get_port_stats", json!({"port":port}))?;
        ensure!(d["port"] == port, "Mismatched history port");
        parse(d["samples"].take())
    }

    pub fn apply(
        &mut self,
        id: &str,
        facts: &Facts,
        before: &Sample,
        action: &Action,
        valid: impl FnOnce() -> bool,
    ) -> Result<WriteResult> {
        let (tool, args) = action.request(facts)?;
        ensure!(before.valid(now()), "Preview expired");
        let (current, specs, _) = self.identify()?;
        ensure!(id == current && *facts == specs, "Device changed");
        let fresh = self.sample(facts, true)?;
        ensure!(
            before.valid(now())
                && before.ports.len() == fresh.ports.len()
                && before
                    .ports
                    .iter()
                    .zip(&fresh.ports)
                    .all(|(a, b)| a.same_load(b) && a.charging == b.charging)
                && before.temperature == fresh.temperature
                && before.display == fresh.display,
            "State changed. Review again."
        );
        if matches!(action, Action::Chime(_)) {
            ensure!(
                fresh
                    .display
                    .as_ref()
                    .and_then(|v| v.idle_display.as_ref())
                    .is_some(),
                "Idle display unavailable"
            )
        }
        ensure!(self.tools.contains(tool), "Unsupported operation");
        ensure!(valid(), "Cancelled on sleep or reconnect");
        // No automatic replay, including when initialization expires during a write.
        let result = self.rpc("tools/call", json!({"name":tool,"arguments":args}));
        let after = self.sample(facts, true).ok();
        let outcome = match result.as_ref().ok().and_then(write_acknowledged) {
            Some(false) => Outcome::Rejected,
            None => Outcome::Unknown,
            Some(true) if after.as_ref().is_some_and(|s| action.confirmed(&fresh, s)) => {
                Outcome::Verified
            }
            Some(true) if action.readable() => Outcome::Unverified,
            Some(true) => Outcome::Accepted,
        };
        Ok(WriteResult {
            outcome,
            before: fresh,
            after,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classify_tool_replies() {
        let text = json!({"content":[{"text": json!({"success":false}).to_string()}]});
        assert_eq!(write_acknowledged(&text), Some(false));
        assert_eq!(write_acknowledged(&json!({"content":[]})), None);
        assert_eq!(
            write_acknowledged(&json!({"structuredContent":{"success":true}})),
            Some(true)
        );
    }
    #[test]
    fn transport_formats_and_redaction() {
        let s = ": heartbeat\r\n\r\ndata: {\"id\":8}\r\n\r\ndata: {\"id\":7,\r\ndata: \"result\":{\"content\":[{\"text\":\"{}\"}]}}\r\n\r\n";
        assert_eq!(
            tool_data(decode(s.as_bytes(), true, 7).unwrap()["result"].clone()).unwrap(),
            json!({})
        );
        assert!(decode(br#"{"id":8}"#.as_slice(), false, 7).is_err());
        assert!(endpoint("http://example.com/secret").is_err());
        assert!(
            !endpoint("https://example.com/secret#bad")
                .unwrap_err()
                .to_string()
                .contains("secret")
        );
        assert!(tool_data(json!({"isError":true,"content":[{"text":"secret"}]})).is_err());
    }
}

#[cfg(test)]
#[test]
#[ignore = "Requires a private HTTPS endpoint on stdin. Reads only."]
fn live_reads() {
    let mut input = zeroize::Zeroizing::new(String::new());
    std::io::stdin().read_line(&mut input).unwrap();
    let mut conn = Connection::new(&input).unwrap();
    let (_, facts, _) = conn.identify().unwrap();
    let snapshot = conn.sample(&facts, true).unwrap();
    assert!(snapshot.display.is_some() && snapshot.temperature.is_some() && snapshot.pd.is_some());
    let count: usize = facts
        .ports
        .iter()
        .map(|s| conn.memory(s.index).unwrap().len())
        .sum();
    println!(
        "{} tools, {} ports, {} PD records, {} history points",
        conn.tools.len(),
        snapshot.ports.len(),
        snapshot.pd.unwrap().len(),
        count
    );
}

#[cfg(test)]
pub(crate) mod mock_tests;
