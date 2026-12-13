use super::Console;
use crate::{
    Desktop, Reading,
    device::{Facts, Port, Sample, Spec},
    mcp::now,
};
use gpui_kit::{AppContext, TestAppContext, base::Root, px, size, test::TestWindowExt};

#[gpui_kit::test]
fn console_review_and_cancel_zh(cx: &mut TestAppContext) {
    console_review_and_cancel(cx, false);
}

#[gpui_kit::test]
fn console_review_and_cancel_en(cx: &mut TestAppContext) {
    console_review_and_cancel(cx, true);
}

fn console_review_and_cancel(cx: &mut TestAppContext, english: bool) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::design::install_theme(cx);
    });
    let state = cx.new(|_| {
        let mut d = Desktop::new(None, true, false);
        d.language = Some(english);
        d.status = Reading::Current;
        d.live.configured = true;
        d.live.key = "test".into();
        let ports: Vec<_> = ["A", "C1", "C2", "C3", "C4"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| Spec {
                index: i + 1,
                name: name.into(),
                power: if i == 0 { 60 } else { 140 },
            })
            .collect();
        let data = ports
            .iter()
            .map(|spec| Port {
                port: spec.index,
                connected: spec.index == 5,
                ..Default::default()
            })
            .collect();
        d.live.facts = Some(Facts {
            product_family: "CP-02S".into(),
            friendly_name_zh: None,
            friendly_name_en: "Mirror".into(),
            max_power_budget: 160,
            ports,
        });
        d.live.snapshot = Some(Sample {
            time: now(),
            ports: data,
            ..Default::default()
        });
        d.live.recent = vec![vec![]; 5];
        d.live.tools.insert("set_charging_strategy".into());
        d.live.tools.insert("set_port_power_allocation".into());
        d.live.tools.extend(
            [
                "set_display_intensity",
                "set_hourly_chime",
                "set_temperature_mode",
            ]
            .map(String::from),
        );
        let facts = d.live.facts.as_ref().unwrap();
        d.live.book.bind("test", facts, false);
        d.live
            .book
            .devices
            .get_mut("test")
            .unwrap()
            .rules
            .push(crate::automation::Rule {
                trigger: crate::automation::Trigger::Daily(1380),
                scene: Some(crate::automation::presets(facts, english, 1)[1].clone()),
                enabled: true,
            });
        d
    });
    let window = cx.open_window(size(px(920.), px(710.)), |window, cx| {
        let console = cx.new(|cx| Console::new(state.clone(), window, cx));
        Root::new(console, window, cx)
    });
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("nav", 1usize), cx);
        window.click("action-Strategy(0)", cx);
        assert!(window.find("apply").visible());
        assert_eq!(state.read(cx).live.pending, 0);
        window.click("add-to-scene", cx);
        assert!(window.find(("remove-step", 0usize)).visible());
        window.click(("preview", 1usize), cx);
        assert!(window.find("apply-scene").visible());
        window.click("cancel-scene", cx);
        window.click(("nav", 7usize), cx);
        window.click(("arm", 0usize), cx);
        assert!(state.read(cx).live.armed.is_none());
        assert!(window.find("apply-scene").visible());
        window.click("cancel-scene", cx);
        assert!(window.try_find("cancel-scene").is_none());
        assert!(state.read(cx).live.armed.is_none());
        window.click(("nav", 1usize), cx);
        window.click("action-Strategy(0)", cx);
        window.click("cancel", cx);
        assert!(window.try_find("apply").is_none());
        window.click(("watts", 0usize), cx);
        window.input("x", cx);
        assert_eq!(window.find("check-allocation").disabled(), Some(true));
        window.click("divide", cx);
        window.click("check-allocation", cx);
        assert!(window.find("apply").visible());
        window.click("cancel", cx);
        assert_eq!(state.read(cx).live.pending, 0);
        for page in 2..10usize {
            window.click(("nav", page), cx);
        }
        assert!(window.find("connect").visible());
    })
    .unwrap();
    state.update(cx, |d, cx| {
        d.scene_request = Some(std::time::Instant::now());
        cx.notify();
    });
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find(("preview", 1usize)).visible());
        window.click(("nav", 9usize), cx);
        window.click("endpoint", cx);
        window.input("https://example.invalid/test-secret", cx);
        assert!(
            !window
                .find("endpoint")
                .value()
                .unwrap_or_default()
                .contains("test-secret")
        );
        window.click(("nav", 7usize), cx);
        window.click(("arm", 0usize), cx);
    })
    .unwrap();
    // The minimum window cannot fit all step and load rows at once.
    cx.simulate_window_resize(window.into(), size(px(660.), px(470.)));
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("apply-scene").visible());
        window.click("cancel-scene", cx);
        assert!(window.try_find("cancel-scene").is_none());
        assert!(state.read(cx).live.armed.is_none());
        assert_eq!(state.read(cx).live.pending, 0);
    })
    .unwrap();
}
