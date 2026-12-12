use super::*;
use std::{
    io::Write,
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
};

const WRITES: [&str; 10] = [
    "set_charging_strategy",
    "set_usba_charging_mode",
    "turn_on_port",
    "turn_off_port",
    "set_port_power_allocation",
    "set_temperature_mode",
    "set_display_intensity",
    "set_status_display_mode",
    "set_idle_display",
    "set_hourly_chime",
];

#[derive(Default)]
pub(crate) struct Mock {
    pub(crate) writes: Vec<(String, Value)>,
    expire_read: bool,
    pub(crate) expire_write: bool,
    reconnects: usize,
    changed: bool,
    rejected: bool,
    idle: String,
    mode: String,
    level: String,
    chime: bool,
    temp: u8,
}

impl Mock {
    fn tool(&mut self, tool: &str, args: &Value) -> Value {
        match tool {
            "get_machine_facts" => {
                json!({"product_family":"CP-02S","friendly_name_en":"Mirror","max_power_budget":160,
                "ports":[{"index":2,"name":"C1","power":140},{"index":1,"name":"A","power":60}]})
            }
            "get_device_info" => json!({"psn":"mock","app_version":"test"}),
            "get_port_details" => {
                json!({"ports":[{"port":1,"connected":false,"vout_mv":0,"iout_ma":0},
                {"port":2,"connected":true,"vout_mv":20000,"iout_ma":1000,"session_id":if self.changed{2}else{1}}]})
            }
            "get_charging_status" => json!({"status_bitmask":2}),
            "get_port_pd_status" => {
                json!({"ports":[{"port":2,"pd_revision":"PD 3.1","has_battery":true}]})
            }
            "get_port_stats" => {
                json!({"port":args["port"],"samples":[{"voltage_mv":20000,"current_ma":1000}]})
            }
            "get_temperature_mode" => json!({"mode":self.temp}),
            "get_display_config" => {
                json!({"level":self.level,"display_mode":self.mode,"idle_display":self.idle,"hourly_chime":self.chime})
            }
            name => {
                match name {
                    "set_temperature_mode" => self.temp = args["mode"].as_u64().unwrap() as u8,
                    "set_display_intensity" => {
                        self.level = args["level"].as_str().unwrap().to_string()
                    }
                    "set_status_display_mode" => {
                        self.mode = args["mode"].as_str().unwrap().to_string()
                    }
                    "set_idle_display" => {
                        self.idle = args["idle_display"].as_str().unwrap().to_string()
                    }
                    "set_hourly_chime" => self.chime = args["enabled"].as_bool().unwrap(),
                    _ => assert!(WRITES.contains(&name)),
                }
                json!({"success":true})
            }
        }
    }
}

pub(crate) fn server() -> (Connection, Arc<Mutex<Mock>>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    let mut client = Connection::new("https://example.invalid").unwrap();
    client.url = Url::parse(&format!("http://{addr}/test")).unwrap();
    client.client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .retry(reqwest::retry::never())
        .build()
        .unwrap();
    let state = Arc::new(Mutex::new(Mock::default()));
    let weak = Arc::downgrade(&state);
    socket.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        while let Some(server) = weak.upgrade() {
            let Ok((mut stream, _)) = socket.accept() else {
                thread::sleep(Duration::from_millis(1));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut len = 0;
            let mut session = false;
            for line in (&mut reader).lines() {
                let line = line.unwrap().to_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.strip_prefix("content-length: ") {
                    len = n.parse::<usize>().unwrap();
                }
                if line.starts_with("mcp-session-id:") {
                    session = true;
                }
            }
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            let req: Value = serde_json::from_slice(&bytes).unwrap();
            let mut m = server.lock().unwrap();
            let mut status = "200 OK";
            let result = match req["method"].as_str().unwrap() {
                "initialize" => {
                    assert!(!session);
                    m.reconnects += 1;
                    json!({"protocolVersion":"2025-06-18"})
                }
                "notifications/initialized" => {
                    assert!(session);
                    json!({})
                }
                "tools/list" => {
                    json!({"tools":READS.iter().chain(&WRITES).map(|name|json!({"name":name})).collect::<Vec<_>>()})
                }
                "tools/call" => {
                    let name = req["params"]["name"].as_str().unwrap();
                    let args = &req["params"]["arguments"];
                    let writing = WRITES.contains(&name);
                    if writing {
                        m.writes.push((name.into(), args.clone()));
                    }
                    if (writing && m.expire_write) || (!writing && m.expire_read) {
                        status = "404 Not Found";
                        m.expire_read = false;
                        m.expire_write = false;
                        json!({})
                    } else if writing && m.rejected {
                        json!({"isError":true})
                    } else {
                        json!({"structuredContent":m.tool(name,args)})
                    }
                }
                other => panic!("unknown request {other}"),
            };
            let body = json!({"id":req["id"],"jsonrpc":"2.0","result":result}).to_string();
            write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nMcp-Session-Id: demo\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    (client, state)
}

#[test]
fn every_control_has_one_validated_call() -> Result<()> {
    let (mut c, m) = server();
    let (key, facts, _) = c.identify()?;
    assert_eq!(facts.ports[0].name, "A");
    let items = [
        Action::Strategy(0),
        Action::Strategy(6),
        Action::Switch(vec![1, 2], true),
        Action::Switch(vec![1], false),
        Action::Allocation(vec![0, 140]),
        Action::Temperature(1),
        Action::Brightness("低".into()),
        Action::Mode("功率显示优先".into()),
        Action::Idle("时间".into()),
        Action::Chime(true),
    ];
    for (i, action) in items.iter().enumerate() {
        let before = c.sample(&facts, true)?;
        assert!(before.ports[1].charging && !before.ports[0].charging);
        assert_eq!(before.total(), 20.);
        assert_eq!(before.pd.as_ref().unwrap()[&2]["pd_revision"], "PD 3.1");
        let result = c.apply(&key, &facts, &before, action, || true)?;
        assert_eq!(
            result.outcome,
            if action.readable() {
                Outcome::Verified
            } else {
                Outcome::Accepted
            }
        );
        assert_eq!(m.lock().unwrap().writes[i].0, WRITES[i]);
    }
    let log = &m.lock().unwrap().writes;
    assert_eq!(log.len(), 10);
    assert_eq!(log[2].1, json!({"ports":[1,2]}));
    assert_eq!(log[4].1, json!({"power_allocation":[0,140]}));
    Ok(())
}

#[test]
fn session_expiry_only_replays_reads() -> Result<()> {
    let (mut client, state) = server();
    let (key, facts, _) = client.identify()?;
    state.lock().unwrap().expire_read = true;
    assert_eq!(client.memory(2)?[0].watts(), 20.);
    let before = client.sample(&facts, true)?;
    state.lock().unwrap().expire_write = true;
    let result = client.apply(
        &key,
        &facts,
        &before,
        &Action::Switch(vec![2], false),
        || true,
    )?;
    assert_eq!(result.outcome, Outcome::Unknown);
    assert!(result.after.is_some());
    assert_eq!(state.lock().unwrap().writes.len(), 1);
    assert_eq!(state.lock().unwrap().reconnects, 3);
    state.lock().unwrap().rejected = true;
    assert_eq!(
        client
            .apply(&key, &facts, &before, &Action::Temperature(1), || true)?
            .outcome,
        Outcome::Rejected
    );
    Ok(())
}

#[test]
fn changed_device_or_preview_never_writes() -> Result<()> {
    let (mut client, state) = server();
    let (key, mut facts, _) = client.identify()?;
    let before = client.sample(&facts, true)?;
    let action = Action::Switch(vec![2], false);
    let mut expired = before.clone();
    expired.time -= MAX_AGE;
    assert!(
        client
            .apply(&key, &facts, &expired, &action, || true)
            .is_err()
    );
    assert!(
        client
            .apply("wrong", &facts, &before, &action, || true)
            .is_err()
    );
    assert!(
        client
            .apply(&key, &facts, &before, &action, || false)
            .is_err()
    );
    state.lock().unwrap().changed = true;
    assert!(
        client
            .apply(&key, &facts, &before, &action, || true)
            .is_err()
    );
    for cmd in [
        Action::Switch(vec![0], false),
        Action::Switch(vec![], true),
        Action::Switch(vec![2, 2], true),
        Action::Switch(vec![3], true),
        Action::Strategy(2),
        Action::Temperature(3),
        Action::Allocation(vec![18]),
        Action::Allocation(vec![17, 100]),
        Action::Allocation(vec![18, 141]),
        Action::Allocation(vec![61, 20]),
        Action::Allocation(vec![21, 140]),
        Action::Brightness("100".into()),
    ] {
        assert!(cmd.request(&facts).is_err());
    }
    facts.product_family = "CP-02".into();
    assert!(Action::Chime(true).request(&facts).is_err());
    assert!(Action::Brightness("高".into()).request(&facts).is_ok());
    assert!(state.lock().unwrap().writes.is_empty());
    Ok(())
}
