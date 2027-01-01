use super::{
    view::{card, column, label, muted, row},
    *,
};
use gpui::{ClipboardItem, Div, Timer, div, prelude::*};
use gpui_component::{
    ActiveTheme,
    button::{Button, ButtonVariants},
    input::Input,
};
use std::{
    process::Command,
    time::{Duration, Instant},
};
use video_sync::diagnostics::Fault;

pub(super) struct Monitor {
    pub(super) open: bool,
    input: Entity<InputState>,
    generation: u64,
    running: bool,
    samples: BTreeMap<String, Sample>,
    error: Option<String>,
}

#[derive(Default)]
struct Sample {
    cpu: Option<(u64, u64)>,
    lines: Vec<String>,
    problem: Option<&'static str>,
    detail: Option<String>,
    since: Option<Instant>,
    warning: Option<&'static str>,
    last_recovery: Option<f64>,
}

impl Sample {
    fn observe(&mut self, mut next: Sample, now: Instant) {
        if let Some(problem) = next.problem {
            let same = self.problem == Some(problem) && self.last_recovery == next.last_recovery;
            let since = if same { self.since.unwrap_or(now) } else { now };
            next.since = Some(since);
            if now.duration_since(since) >= Duration::from_secs(15) {
                next.warning = Some(problem);
                if let Some(detail) = next.detail.take() {
                    next.lines.push(detail);
                }
            }
        }
        *self = next;
    }

    fn disconnected(error: String) -> Self {
        let problem = if error.contains("Host key verification failed")
            || error.contains("IDENTIFICATION HAS CHANGED")
        {
            "Verify this player’s SSH host key in Terminal before reconnecting."
        } else if error.contains("Permission denied") {
            "Check that your SSH agent has the private key selected for Developer Mode."
        } else {
            "Cannot reach the monitor. Check player power, network, hostname and Developer Mode."
        };
        Self {
            lines: vec!["Reconnecting…".into()],
            problem: Some(problem),
            detail: Some(error),
            ..Self::default()
        }
    }
}

impl Monitor {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Wizard>) -> Self {
        Self {
            open: false,
            input: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Player hostnames or IP addresses, separated by spaces")
            }),
            generation: 0,
            running: false,
            samples: BTreeMap::new(),
            error: None,
        }
    }
    fn stop(&mut self) {
        self.running = false;
        self.generation += 1;
    }
}

fn hosts(input: &str) -> Option<BTreeSet<String>> {
    let hosts: BTreeSet<_> = input.split_whitespace().map(str::to_owned).collect();
    (!hosts.is_empty()
        && hosts.iter().all(|h| {
            h.len() <= 253
                && !h.starts_with('-')
                && h.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        }))
    .then_some(hosts)
}

fn poll(host: &str) -> Result<String, String> {
    let result = Command::new("/usr/bin/ssh")
        .args([
            "-nT",
            "-oBatchMode=yes",
            "-oConnectTimeout=4",
            "-oServerAliveInterval=4",
            "-oServerAliveCountMax=1",
            "-oStrictHostKeyChecking=yes",
            &format!("player@{host}"),
            "video-debug status",
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(format!(
            "SSH failed · {}",
            String::from_utf8_lossy(&result.stderr)
                .trim()
                .chars()
                .take(220)
                .collect::<String>()
        ));
    }
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}

fn sample(text: &str, previous: Option<(u64, u64)>) -> Option<Sample> {
    let mut rows = text.lines();
    let build = rows.next()?;
    let uptime = rows
        .next()?
        .split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()?;
    let temp = rows
        .next()?
        .parse::<f64>()
        .map(|t| format!("{:.1} °C", t / 1000.))
        .unwrap_or_else(|_| "—".into());
    let memory = rows.next()?.parse::<u64>().ok()? / 1024;
    let load = rows.next()?.split_whitespace().next()?;
    let signal = rows.next()?.trim_end_matches('.');
    let voltage = rows.next()?;
    let power = match voltage {
        "1" => "Voltage —",
        "0" => "Voltage OK",
        _ => "Voltage unavailable",
    };
    let counters = rows
        .next()?
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let total = counters.iter().sum::<u64>();
    let idle = *counters.get(3)? + *counters.get(4)?;
    let cpu = match previous {
        Some((a, b)) if total > a && idle >= b => format!(
            "{:.0}%",
            100. * (1. - (idle - b) as f64 / (total - a) as f64)
        ),
        _ => "—".into(),
    };
    let mut lines = vec![
        format!("{build} · up {uptime:.0}s · CPU {cpu} · load {load} · {memory} MiB available"),
        format!(
            "{temp} · {power} · Wi-Fi {}",
            if signal == "-" {
                "—".to_owned()
            } else {
                format!("{signal} dBm")
            }
        ),
    ];
    let events: Vec<serde_json::Value> = rows
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let mut problem = None;
    let mut detail = None;
    // The tail can include a recovery and another outage between polls.
    // Reset the timer even if the newest symptoms look identical.
    let mut last_recovery = None;
    let health = || events.iter().rev().filter(|e| e["event"] == "health");
    if build == "paused" {
        lines.push("Playback paused by developer".into());
    } else if let Some(last) = events.last() {
        let age = uptime - last["uptime_s"].as_f64().unwrap_or(0.);
        if matches!(
            last["event"].as_str(),
            Some("error" | "cluster_error" | "reacquire")
        ) {
            last_recovery = health().next().and_then(|e| e["uptime_s"].as_f64());
            lines.push("Retrying playback…".into());
            // Older players only recorded the raw reason. A retry may also
            // be an intentional session change, with no actionable fault.
            if let Ok(fault) = serde_json::from_value::<Fault>(last["fault"].clone()) {
                problem = Some(fault.advice());
            } else if last["event"] == "cluster_error" {
                problem = Some(Fault::Setup.advice());
            } else if last.get("fault").is_none()
                && (last["event"] == "error"
                    || events
                        .iter()
                        .rev()
                        .nth(1)
                        .is_some_and(|e| e["event"] == "error"))
            {
                problem = Some(
                    "Playback keeps failing. Check the player log and verify the clip and network settings.",
                );
            }
            detail = last["reason"]
                .as_str()
                .or(last["error"].as_str())
                .map(str::to_owned);
        } else {
            lines.push(format!(
                "Latest event · {} · {age:.1}s ago",
                last["event"].as_str().unwrap_or("unknown")
            ));
            if age > 15. {
                problem = Some(
                    "Player updates stopped. Check power and inspect the live logs for a stalled player.",
                );
            }
        }
        if let Some(h) = events
            .iter()
            .rev()
            .take_while(|v| matches!(v["event"].as_str(), Some("health" | "frame_gap")))
            .find(|v| v["event"] == "health")
        {
            if problem.is_none() && (h["mode"] == "local" || h["sync_age_s"].as_f64()? >= 15.) {
                last_recovery = health()
                    .find(|e| {
                        e["mode"] == "shared"
                            && e["sync_age_s"].as_f64().is_some_and(|age| age < 15.)
                    })
                    .and_then(|e| e["uptime_s"].as_f64());
                problem = Some(Fault::Network.advice());
            }
            lines.push(format!(
                "{} · {} · leader {} · term {} · frame {} · skipped {}",
                h["node"].as_str()?,
                h["mode"].as_str()?,
                h["leader"].as_str().unwrap_or("—"),
                h["term"],
                h["absolute_frame"],
                h["dropped"]
            ));
            lines.push(format!(
                "Clock mapping {:+.1} ms · RTT {:.1} ms · sync age {:.2}s · delivery {:.1} ms",
                h["clock_offset_ms"].as_f64()?,
                h["rtt_ms"].as_f64()?,
                h["sync_age_s"].as_f64()?,
                h["deliver_ms"].as_f64()?
            ));
            lines.push(format!(
                "Session {} · sample {:.1}s old",
                h["session_id"].as_str()?,
                uptime - h["uptime_s"].as_f64()?
            ));
        }
    } else {
        lines.push("Waiting for player telemetry".into());
        problem = Some("No playback data. Check the player settings and video on this SD card.");
    }
    Some(Sample {
        cpu: Some((total, idle)),
        lines,
        last_recovery,
        problem: problem.or_else(|| {
            (voltage == "1").then_some("Low voltage. Check the power supply and USB cable.")
        }),
        detail,
        ..Sample::default()
    })
}

fn copy(id: impl Into<gpui::ElementId>, title: &'static str, value: String) -> Button {
    Button::new(id)
        .outline()
        .label(title)
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(value.clone())))
}

impl Wizard {
    pub(super) fn access(&self) -> Option<&provision::Access> {
        self.result
            .as_ref()
            .and_then(|r| r.access.as_ref())
            .or_else(|| self.batch.as_ref()?.access.as_ref())
    }
    pub(super) fn access_view(&self, access: &provision::Access, cx: &Context<Self>) -> Div {
        card(cx).child(label("Developer access"))
            .when_some(access.private_wifi.as_ref(),|view,(prefix,key)|view
                .child(muted(cx).child(format!("Join {prefix}<host rank> with the raw WPA2 key. Dashboard cards assign addresses automatically. Otherwise use 10.42.0.250 with subnet mask 255.255.255.0 and restore DHCP afterwards.")))
                .child(copy("copy-psk","Copy private Wi-Fi key",key.clone())))
            .children(access.hosts.iter().enumerate().map(|(i,host)|row().flex_wrap()
                .child(label(format!("{} · {host}",self.players[i].name.read(cx).value())))
                .child(copy(("ssh",i),"Copy SSH command",format!("ssh player@{host}")))))
    }

    pub(super) fn open_monitor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(access) = self.access() {
            let names = access.hosts.join(" ");
            self.monitor
                .input
                .update(cx, |input, cx| input.set_value(names, window, cx));
        }
        self.monitor.open = true;
        self.monitor.samples.clear();
        self.monitor.error = None;
        cx.notify();
    }

    fn start_monitor(&mut self, cx: &mut Context<Self>) {
        let Some(hosts) = hosts(&self.monitor.input.read(cx).value()) else {
            self.monitor.error = Some("Enter one or more hostnames or IPv4 addresses.".into());
            cx.notify();
            return;
        };
        self.monitor.samples.clear();
        self.monitor.running = true;
        self.monitor.error = None;
        let generation = self.monitor.generation;
        for host in hosts {
            self.monitor.samples.insert(host.clone(), Sample::default());
            cx.spawn(async move |wizard, cx| {
                loop {
                    let target = host.clone();
                    let result = cx.background_spawn(async move { poll(&target) }).await;
                    if !wizard
                        .update(cx, |wizard, cx| {
                            if wizard.monitor.generation != generation {
                                return false;
                            }
                            let entry = wizard.monitor.samples.get_mut(&host).unwrap();
                            let next = result
                                .and_then(|text| {
                                    sample(&text, entry.cpu)
                                        .ok_or("Unexpected status response".to_owned())
                                })
                                .unwrap_or_else(Sample::disconnected);
                            entry.observe(next, Instant::now());
                            cx.notify();
                            true
                        })
                        .unwrap_or(false)
                    {
                        break;
                    }
                    Timer::after(Duration::from_secs(3)).await;
                    if !wizard
                        .read_with(cx, |wizard, _| wizard.monitor.generation == generation)
                        .unwrap_or(false)
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }

    pub(super) fn monitor_view(&self, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let running = self.monitor.running;
        div().id("monitor-content").size_full().overflow_y_scroll().bg(cx.theme().background).text_color(cx.theme().foreground)
            .child(column().p_6().gap_4()
                .child(row().child(div().text_2xl().child("Live monitor")).child(div().flex_1())
                    .child(Button::new("close").outline().label("Back to Dashboard").on_click(cx.listener(move |wizard,_,_,cx|{
                        wizard.monitor.stop();wizard.monitor.open=false;cx.notify();
                    }))))
                .child(muted(cx).child("First connect in Terminal to verify each SSH host key. Use the Mac’s SSH agent or default identity. Samples are independent and cannot establish visible HDMI sync."))
                .child(row().child(div().flex_1().min_w_0().child(Input::new(&self.monitor.input).disabled(running)))
                    .child(Button::new("poll").primary().label(if running{"Stop"}else{"Connect"}).on_click(cx.listener(move |wizard,_,_,cx|{
                        if running{wizard.monitor.stop();cx.notify();}else{wizard.start_monitor(cx);}
                    }))))
                .when_some(self.monitor.error.clone(),|view,e|view.child(label(e)))
                .when(!running && !self.monitor.samples.is_empty(),|view|view.child(label("Stopped · last readings")))
                .child(row().flex_wrap().items_start().children(self.monitor.samples.iter().enumerate().map(|(i,(host,sample))|
                    card(cx).flex_1().min_w(px(400.)).child(label(host.clone()))
                        .when_some(sample.warning, |view, warning| view.child(div().text_color(cx.theme().danger).child(warning)))
                        .when(sample.lines.is_empty(),|view|view.child(muted(cx).child("Connecting…")))
                        .children(sample.lines.iter().map(|line|muted(cx).child(line.clone())))
                        .child(row().child(copy(("login",i),"Copy SSH",format!("ssh player@{host}")))
                            .child(copy(("logs",i),"Copy live logs command",format!("ssh player@{host} video-debug logs"))))
                ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn monitor_large_installation() {
        let names: Vec<_> = (0..27).map(super::super::default_player_name).collect();
        assert_eq!(names[25], "video-z");
        assert_eq!(names[26], "video-27");
        assert_eq!(hosts(&names.join(" ")).unwrap().len(), names.len());
    }

    #[test]
    fn parse_hosts_and_status() {
        assert_eq!(hosts("10.42.0.1 video-b.local").unwrap().len(), 2);
        for invalid in ["", "-p22", "pi;cmd", "player@pi", "$(date)"] {
            assert!(hosts(invalid).is_none());
        }
        let input = INPUT;
        let health = r#"{"event":"health","node":"video-a","mode":"shared","leader":"video-b","absolute_frame":300,"term":2,"dropped":2,"clock_offset_ms":22.1,"rtt_ms":2.5,"sync_age_s":0.5,"deliver_ms":2,"session_id":"abcd","uptime_s":54}"#;
        let data = sample(&format!("{input}{health}"), Some((50, 25)))
            .unwrap()
            .lines
            .join(" ");
        for s in [
            "50%",
            "50.0 °C",
            "100 MiB",
            "-52 dBm",
            "leader video-b",
            "frame 300",
            "1.1s old",
        ] {
            assert!(data.contains(s), "{data}");
        }
        let failure=sample(&format!("{input}{health}\n{{\"event\":\"error\",\"error\":\"decoder failed\",\"uptime_s\":55}}"),None).unwrap().lines.join(" ");
        assert!(!failure.contains("decoder failed") && !failure.contains("frame 300"));
    }

    #[test]
    fn healthy_frame_between_retry_polls_restarts_grace() {
        let now = Instant::now();
        let mut host = Sample::default();
        host.observe(sample(&format!("{INPUT}{VIDEO}"), None).unwrap(), now);
        let recovered = r#"{"event":"health","uptime_s":51}"#;
        let next = sample(&format!("{INPUT}{recovered}\n{VIDEO}"), None).unwrap();
        host.observe(next, now + Duration::from_secs(16));
        assert!(host.warning.is_none());
    }

    const INPUT: &str = "bundled\n55.1 0\n50000\n102400\n0.2 0 0\n-52.\n-\ncpu 50 0 0 50 0\n";
    const VIDEO: &str = r#"{"event":"error","fault":"video","error":"EOS","uptime_s":52}
{"event":"reacquire","fault":"video","reason":"EOS","uptime_s":52}"#;

    #[test]
    fn retries_need_continuous_evidence_and_clear_on_recovery() {
        let now = Instant::now();
        let mut host = Sample::default();
        let retry = || sample(&format!("{INPUT}{VIDEO}"), None).unwrap();
        for seconds in [0, 9, 14] {
            host.observe(retry(), now + Duration::from_secs(seconds));
            assert!(host.warning.is_none());
            assert!(!host.lines.join(" ").contains("EOS"));
        }
        host.observe(retry(), now + Duration::from_secs(15));
        assert_eq!(host.warning, Some(Fault::Video.advice()));
        assert!(host.lines.join(" ").contains("EOS"));
        let paused = sample(
            &format!("{INPUT}{VIDEO}").replace("bundled", "paused"),
            None,
        )
        .unwrap();
        host.observe(paused, now + Duration::from_secs(16));
        assert!(host.warning.is_none());
        host.observe(retry(), now + Duration::from_secs(17));
        assert!(host.warning.is_none());
        host.observe(
            Sample::disconnected("Permission denied".into()),
            now + Duration::from_secs(32),
        );
        assert!(host.warning.is_none());
        host.observe(
            Sample::disconnected("Permission denied".into()),
            now + Duration::from_secs(47),
        );
        assert!(host.warning.unwrap().contains("SSH agent"));
    }

    #[test]
    fn sync_recovers_without_warning_and_cumulative_drops_are_not_faults() {
        let now = Instant::now();
        let mut host = Sample::default();
        let reading = |mode: &str, age: f64| {
            let health = serde_json::json!({"event":"health","node":"a","mode":mode,"absolute_frame":300,
                "dropped":42,"clock_offset_ms":22.1,"rtt_ms":2.5,"sync_age_s":age,"deliver_ms":2,
                "session_id":"abcd","uptime_s":54});
            sample(&format!("{INPUT}{health}"), None).unwrap()
        };
        host.observe(reading("local", 9.33), now);
        host.observe(reading("shared", 0.1), now + Duration::from_secs(10));
        assert!(host.problem.is_none());
        host.observe(reading("local", 18.), now + Duration::from_secs(16));
        assert!(host.warning.is_none());
        host.observe(reading("local", 33.), now + Duration::from_secs(31));
        assert_eq!(host.warning, Some(Fault::Network.advice()));
        host.observe(reading("shared", 0.1), now + Duration::from_secs(32));
        assert!(host.warning.is_none());
    }
}
