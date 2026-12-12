//! Auxiliary sources have no path to the command executor or MCP history.
use crate::mcp::now;
use anyhow::{Result, anyhow, bail, ensure};
use async_channel::{Receiver, Sender};
use prost::Message;
use reqwest::{Url, blocking::Client, redirect::Policy};
use rumqttc::{
    Transport,
    v5::{
        Client as Subscriber, Event, Incoming, MqttOptions, RecvTimeoutError,
        mqttbytes::{QoS, v5::SubscribeReasonCode},
    },
};
use std::{
    collections::BTreeMap,
    io::Read,
    net::Ipv4Addr,
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const MAX_BYTES: usize = 262144;

pub enum Source {
    Http(String, bool),
    Mqtt {
        address: String,
        user: Zeroizing<String>,
        password: Zeroizing<String>,
    },
}

#[derive(Debug)]
pub struct Metrics {
    pub at: i64,
    pub source: &'static str,
    pub ports: Vec<(u32, f64, f64)>,
    pub budget: Option<(u32, u32)>,
    pub caps: Vec<(u32, u32)>,
}
impl Metrics {
    fn values(source: &'static str, ports: Vec<(u32, f64, f64)>) -> Result<Self> {
        ensure!(
            !ports.is_empty() && ports.len() <= 32,
            "没有可识别的端口读数 / No supported port readings"
        );
        let mut seen = std::collections::BTreeSet::new();
        for &(id, mv, ma) in &ports {
            ensure!(
                id < 32
                    && seen.insert(id)
                    && (0.0..=100000.).contains(&mv)
                    && (0.0..=50000.).contains(&ma),
                "无效读数 / Invalid readings"
            );
        }
        Ok(Self {
            at: now(),
            source,
            ports,
            budget: None,
            caps: vec![],
        })
    }
}

#[derive(Default)]
pub struct Feed {
    rx: Option<Receiver<Result<Metrics>>>,
    pub data: Option<Metrics>,
    pub error: String,
}
impl Feed {
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }
    pub fn stop(&mut self) {
        *self = Self::default();
    }
    pub fn start(&mut self, source: Source) {
        self.stop();
        let (tx, rx) = async_channel::bounded(2);
        self.rx = Some(rx);
        thread::spawn(move || {
            let result = match source {
                Source::Http(address, json) => poll(&address, json, &tx),
                Source::Mqtt {
                    address,
                    user,
                    password,
                } => subscribe(&address, &user, &password, &tx),
            };
            if let Err(e) = result {
                let _ = tx.send_blocking(Err(e));
            }
        });
    }
    pub fn update(&mut self) -> bool {
        let Some(rx) = &self.rx else {
            return false;
        };
        while let Ok(event) = rx.try_recv() {
            match event {
                Ok(m) => self.data = Some(m),
                Err(e) => self.error = e.to_string(),
            }
        }
        if rx.is_closed() && rx.is_empty() {
            self.rx = None;
            if self.error.is_empty() {
                self.error = "数据流结束 / Stream ended".into();
            }
        }
        true
    }
}

fn local_ip(value: &str) -> Result<Ipv4Addr> {
    let addr: Ipv4Addr = value
        .parse()
        .map_err(|_| anyhow!("请填写局域网 IPv4 / Use a LAN IPv4 address"))?;
    ensure!(
        addr.is_private() || addr.is_loopback(),
        "仅允许私有 IPv4 / Private IPv4 only"
    );
    Ok(addr)
}
fn poll(address: &str, json: bool, tx: &Sender<Result<Metrics>>) -> Result<()> {
    let (addr, port) = address.split_once(':').unwrap_or((address, "80"));
    let host = local_ip(addr)?;
    let port = port
        .parse::<u16>()
        .ok()
        .filter(|v| *v > 0)
        .ok_or_else(|| anyhow!("Invalid port"))?;
    let path = if json { "metrics.json" } else { "metrics" };
    let url = format!("http://{host}:{port}/{path}");
    let client = Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|_| anyhow!("HTTP client unavailable"))?;
    while !tx.is_closed() {
        let res = client
            .get(&url)
            .send()
            .map_err(|_| anyhow!("本地设备连接失败 / LAN connection failed"))?;
        ensure!(
            res.status().is_success(),
            "Metrics HTTP {}",
            res.status().as_u16()
        );
        let mut data = String::new();
        res.take((MAX_BYTES + 1) as u64)
            .read_to_string(&mut data)
            .map_err(|_| anyhow!("Invalid metrics encoding"))?;
        ensure!(data.len() <= MAX_BYTES, "Metrics response too large");
        let m = if json {
            from_json(&data)?
        } else {
            prometheus(&data)?
        };
        if tx.send_blocking(Ok(m)).is_err() {
            break;
        }
        thread::sleep(Duration::from_secs(3));
    }
    Ok(())
}

fn from_json(text: &str) -> Result<Metrics> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|_| anyhow!("Invalid metrics JSON"))?;
    let ports = v["ports"]
        .as_array()
        .ok_or_else(|| anyhow!("Expected a ports array"))?;
    let mut rows = vec![];
    for (i, p) in ports.iter().enumerate() {
        let id = match p.get("id").or_else(|| p.get("port_id")) {
            Some(n) => n
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
                .ok_or_else(|| anyhow!("Invalid port id"))?,
            None => i as u32,
        };
        let read = |keys: [&str; 3]| {
            keys.iter()
                .find_map(|k| p[*k].as_f64())
                .ok_or_else(|| anyhow!("缺少电压或电流 / Expected mV and mA"))
        };
        rows.push((
            id,
            read(["voltage_mv", "vout_mv", "voltage"])?,
            read(["current_ma", "iout_ma", "current"])?,
        ));
    }
    Metrics::values("JSON", rows)
}

fn prometheus(text: &str) -> Result<Metrics> {
    let mut pairs = BTreeMap::<u32, [Option<f64>; 2]>::new();
    for line in text.lines() {
        let Some((name, rest)) = line.trim().split_once('{') else {
            continue;
        };
        let column = match name {
            "ionbridge_port_voltage" => 0,
            "ionbridge_port_current" => 1,
            _ => continue,
        };
        let (labels, sample) = rest
            .split_once('}')
            .ok_or_else(|| anyhow!("Missing labels"))?;
        let id = labels
            .split(',')
            .find_map(|s| {
                s.trim()
                    .strip_prefix("id=\"")?
                    .strip_suffix('"')?
                    .parse()
                    .ok()
            })
            .ok_or_else(|| anyhow!("Missing id"))?;
        let value = sample
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| anyhow!("Invalid value"))?;
        ensure!(
            pairs.entry(id).or_default()[column]
                .replace(value)
                .is_none(),
            "Duplicate metric"
        );
    }
    let mut rows = vec![];
    for (id, pair) in pairs {
        let [Some(mv), Some(ma)] = pair else {
            bail!("Incomplete metrics")
        };
        rows.push((id, mv, ma));
    }
    Metrics::values("Prometheus", rows)
}

// Wire numbers follow TelemetryData in the manufacturer's MQTT reference.
// Ignore unrelated fields, including identifiers, without logging payloads.
#[derive(Clone, Message)]
struct Envelope {
    #[prost(message, optional, tag = "30")]
    history: Option<Historical>,
    #[prost(message, optional, tag = "31")]
    allocation: Option<Allocation>,
}
#[derive(Clone, Message)]
struct Historical {
    #[prost(message, repeated, tag = "1")]
    data: Vec<PortData>,
}
#[derive(Clone, Message)]
struct PortData {
    #[prost(uint32, tag = "1")]
    port: u32,
    #[prost(message, repeated, tag = "2")]
    stats: Vec<Stat>,
}
#[derive(Clone, Message)]
struct Stat {
    #[prost(uint32, tag = "1")]
    voltage: u32,
    #[prost(uint32, tag = "2")]
    current: u32,
}
#[derive(Clone, Message)]
struct Allocation {
    #[prost(uint32, tag = "1")]
    budget: u32,
    #[prost(uint32, tag = "2")]
    remaining: u32,
    #[prost(message, repeated, tag = "5")]
    ports: Vec<Cap>,
}
#[derive(Clone, Message)]
struct Cap {
    #[prost(uint32, tag = "1")]
    cap: u32,
    #[prost(uint32, tag = "2")]
    usage: u32,
}

fn decode(bytes: &[u8]) -> Result<Option<Metrics>> {
    let v = Envelope::decode(bytes).map_err(|_| anyhow!("Unsupported telemetry payload"))?;
    if let Some(h) = v.history {
        let ports = h
            .data
            .iter()
            .filter_map(|p| {
                let s = p.stats.last()?;
                Some((p.port, s.voltage as f64, s.current as f64))
            })
            .collect();
        return Metrics::values("MQTT · PowerHistoricalData", ports).map(Some);
    }
    if let Some(a) = v.allocation {
        ensure!(
            a.ports.len() <= 32 && a.budget > 0 && a.remaining <= a.budget,
            "Invalid allocation data"
        );
        return Ok(Some(Metrics {
            at: now(),
            source: "MQTT · PowerAllocationData",
            ports: vec![],
            budget: Some((a.budget, a.remaining)),
            caps: a.ports.iter().map(|p| (p.cap, p.usage)).collect(),
        }));
    }
    Ok(None)
}
fn subscribe(
    address: &str,
    user: &str,
    password: &str,
    tx: &Sender<Result<Metrics>>,
) -> Result<()> {
    let u = Url::parse(address).map_err(|_| anyhow!("Use mqtts://host:8883/PSN"))?;
    let psn = u.path().strip_prefix('/').unwrap_or_default();
    ensure!(
        u.username().is_empty()
            && u.password().is_none()
            && u.query().is_none()
            && u.fragment().is_none()
            && (1..=48).contains(&psn.len())
            && psn.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "Use mqtts://host:8883/PSN"
    );
    let host = u.host_str().ok_or_else(|| anyhow!("Missing broker"))?;
    let tls = u.scheme() == "mqtts";
    if !tls {
        ensure!(
            u.scheme() == "mqtt" && user.is_empty() && password.is_empty(),
            "认证需要 MQTT over TLS / Credentials require TLS"
        );
        local_ip(host)?;
    }
    let mut options = MqttOptions::new(
        format!("cs-{}-{}", std::process::id(), now()),
        host,
        u.port().unwrap_or(if tls { 8883 } else { 1883 }),
    );
    if tls {
        options.set_transport(Transport::tls_with_default_config());
    }
    if !user.is_empty() {
        options.set_credentials(user, password);
    } else {
        ensure!(password.is_empty(), "Missing username");
    }
    options
        .set_connection_timeout(6)
        .set_max_packet_size(Some(MAX_BYTES as u32))
        .set_keep_alive(Duration::from_secs(20));
    let (client, mut connection) = Subscriber::new(options, 8);
    let prefix = format!("device/{psn}/telemetry/");
    client
        .subscribe(format!("{prefix}+"), QoS::AtMostOnce)
        .map_err(|_| anyhow!("Subscription failed"))?;
    let mut deadline = Some(Instant::now() + Duration::from_secs(30));
    let mut accepted = false;
    while !tx.is_closed() {
        if deadline.is_some_and(|d| Instant::now() > d) {
            bail!("未收到支持的电量遥测 / No supported power telemetry received");
        }
        match connection.recv_timeout(Duration::from_secs(if accepted { 1 } else { 7 })) {
            Ok(Ok(Event::Incoming(Incoming::SubAck(ack)))) => {
                ensure!(
                    matches!(
                        ack.return_codes.as_slice(),
                        [SubscribeReasonCode::Success(_)]
                    ),
                    "订阅被拒绝 / Subscription rejected"
                );
                accepted = true;
            }
            Ok(Ok(Event::Incoming(Incoming::Publish(p)))) if accepted && !p.retain => {
                if let Ok(topic) = std::str::from_utf8(&p.topic)
                    && let Some(kind) = topic.strip_prefix(&prefix)
                    && !kind.is_empty()
                    && !kind.contains('/')
                    && let Some(m) = decode(&p.payload)?
                {
                    deadline = None;
                    let _ = tx.force_send(Ok(m));
                }
            }
            Ok(Ok(Event::Incoming(Incoming::Disconnect(_)))) => bail!("Broker disconnected"),
            Ok(Ok(_)) | Err(RecvTimeoutError::Timeout) => {}
            _ => bail!("MQTT 连接失败 / MQTT connection failed"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::{TcpListener, TcpStream},
    };

    #[test]
    fn validate_metrics_and_transport_boundaries() {
        let data = "ionbridge_port_current{id=\"0\"} 2500\nionbridge_port_voltage{id=\"0\"} 5000\n";
        let m = prometheus(data).unwrap();
        assert_eq!(m.ports, [(0, 5000., 2500.)]);
        assert!(prometheus(&data.replace("2500", "NaN")).is_err());
        assert!(prometheus(&data.replace("current", "temperature")).is_err());
        assert!(from_json(r#"{"ports":[{"id":1,"voltage":5000}]}"#).is_err());
        assert!(local_ip("8.8.8.8").is_err());
        let tx = async_channel::bounded(1).0;
        assert!(subscribe("mqtt://127.0.0.1/abc", "name", "secret", &tx).is_err());
        assert!(subscribe("mqtts://example.invalid/+/admin", "", "", &tx).is_err());
        let bytes = Envelope {
            history: None,
            allocation: Some(Allocation {
                budget: 160,
                remaining: 50,
                ports: vec![Cap { cap: 60, usage: 32 }],
            }),
        }
        .encode_to_vec();
        assert_eq!(decode(&bytes).unwrap().unwrap().caps, [(60, 32)]);
    }
    fn packet(stream: &mut TcpStream, kind: u8) -> Vec<u8> {
        let mut head = [0; 2];
        stream.read_exact(&mut head).unwrap();
        assert_eq!(head[0], kind);
        assert!(head[1] < 128);
        let mut b = vec![0; head[1] as usize];
        stream.read_exact(&mut b).unwrap();
        b
    }
    fn wait(feed: &mut Feed) {
        for _ in 0..200 {
            feed.update();
            if feed.data.is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("Feed error: {}", feed.error)
    }
    #[test]
    fn lan_poll_validates_before_display() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let server = thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let mut buf = [0; 2048];
            let n = stream.read(&mut buf).unwrap();
            assert!(buf[..n].starts_with(b"GET /metrics.json "));
            let data = r#"{"ports":[{"id":0,"voltage_mv":20000,"current_ma":3000}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                data.len(),
                data
            )
            .unwrap();
        });
        let mut f = Feed::default();
        f.start(Source::Http(addr.to_string(), true));
        wait(&mut f);
        assert_eq!(f.data.as_ref().unwrap().ports, [(0, 20000., 3000.)]);
        f.stop();
        assert!(!f.running());
        server.join().unwrap();
        Ok(())
    }
    #[test]
    fn mqtt_v5_subscription_only_accepts_selected_telemetry() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let server = thread::spawn(move || {
            let mut s = listener.accept().unwrap().0;
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let connect = packet(&mut s, 0x10);
            assert_eq!(&connect[2..7], b"MQTT\x05");
            s.write_all(&[0x20, 3, 0, 0, 0]).unwrap();
            let sub = packet(&mut s, 0x82);
            assert_eq!(&sub[5..sub.len() - 1], b"device/abc/telemetry/+");
            s.write_all(&[0x90, 4, sub[0], sub[1], 0, 0]).unwrap();
            let bytes = Envelope {
                history: Some(Historical {
                    data: vec![PortData {
                        port: 1,
                        stats: vec![Stat {
                            voltage: 9000,
                            current: 2000,
                        }],
                    }],
                }),
                allocation: None,
            }
            .encode_to_vec();
            for name in ["device/other/telemetry/30", "device/abc/telemetry/30"] {
                let mut frame = vec![
                    0x30,
                    (3 + name.len() + bytes.len()) as u8,
                    0,
                    name.len() as u8,
                ];
                frame.extend(name.as_bytes());
                frame.push(0);
                if name.contains("other") {
                    frame.extend(vec![0xff; bytes.len()]);
                } else {
                    frame.extend(&bytes);
                }
                s.write_all(&frame).unwrap();
            }
            thread::sleep(Duration::from_millis(150));
        });
        let mut f = Feed::default();
        f.start(Source::Mqtt {
            address: format!("mqtt://{addr}/abc"),
            user: Zeroizing::new(String::new()),
            password: Zeroizing::new(String::new()),
        });
        wait(&mut f);
        assert_eq!(f.data.as_ref().unwrap().ports, [(1, 9000., 2000.)]);
        f.stop();
        server.join().unwrap();
        Ok(())
    }
}
