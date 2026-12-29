use super::{
    view::{card, column, label, muted, row},
    *,
};
use crate::installations::{self, Installation};
use crate::updates;
use gpui::{Div, FontWeight, Timer, div, img, prelude::*, rgb};
use gpui_component::{
    Disableable,
    button::{Button, ButtonVariants},
    input::Input,
    progress::Progress,
};
use std::time::{Duration, Instant};
use video_sync::dashboard::{Command, Status, query};

#[derive(Clone, Copy, PartialEq)]
enum Transfer {
    Import,
    Export,
}

#[derive(Clone, Copy)]
enum PendingAction {
    Now,
    Schedule,
    Cancel,
    Discard,
}

pub(super) struct Panel {
    restart_time: Entity<InputState>,
    pending: BTreeMap<String, (Installation, updates::Pending)>,
    pub open: bool,
    generation: u64,
    items: Vec<Installation>,
    selected: Option<usize>,
    expanded: Option<usize>,
    samples: BTreeMap<(usize, usize), Sample>,
    message: String,
    password: Entity<InputState>,
    rename: Entity<InputState>,
    seek: Entity<InputState>,
    manage: bool,
    transfer: Option<Transfer>,
    transferring: bool,
    busy: bool,
    pub(super) updating: bool,
    package: Option<crate::updates::Package>,
    // Background seeks continue if the user leaves and reopens an installation.
    seeking: std::collections::BTreeSet<String>,
}
#[derive(Default)]
struct Sample {
    status: Option<Status>,
    seen: Option<Instant>,
    issue: Option<(String, Instant)>,
    cpu: Option<f64>,
    error: String,
}
impl Sample {
    fn observe(&mut self, result: anyhow::Result<Status>, now: Instant) {
        match result {
            Ok(s) => {
                self.cpu = self.status.as_ref().and_then(|last| {
                    let (total, idle) = s.cpu?;
                    let (old, rest) = last.cpu?;
                    let elapsed = total.checked_sub(old)?;
                    (elapsed > 0).then(|| {
                        100. * elapsed.saturating_sub(idle.saturating_sub(rest)) as f64
                            / elapsed as f64
                    })
                });
                let problem = s.fault.clone().or_else(|| {
                    if s.hdmi.as_deref() == Some("disconnected") {
                        return Some(
                            "No HDMI display detected. Check the cable and display power.".into(),
                        );
                    }
                    if !s.shared {
                        Some("Playing independently. Check network connectivity and quorum.".into())
                    } else if self
                        .status
                        .as_ref()
                        .is_some_and(|last| last.session == s.session && s.dropped > last.dropped)
                    {
                        Some("Repeated frame drops. Check video and decoder performance.".into())
                    } else {
                        None
                    }
                });
                if problem.as_ref() != self.issue.as_ref().map(|i| &i.0) {
                    self.issue = problem.map(|p| (p, now))
                }
                self.status = Some(s);
                self.seen = Some(now);
                self.error.clear();
            }
            Err(e) => {
                self.status = None;
                self.issue = None;
                self.error = format!("{e:#}");
            }
        }
    }
    fn live(&self) -> Option<&Status> {
        self.status.as_ref().filter(|_| {
            self.seen
                .is_some_and(|t| t.elapsed() < Duration::from_secs(6))
        })
    }
    fn warning(&self) -> Option<&str> {
        self.issue
            .as_ref()
            .filter(|(_, t)| t.elapsed() >= Duration::from_secs(15))
            .map(|i| i.0.as_str())
    }
}
// Check every configured player, including any missing samples. This is
// also the completion condition after a command, independent of poll order.
fn confirmed<'a>(
    players: impl Iterator<Item = Option<&'a Status>>,
    session: &str,
    revision: u64,
    paused: bool,
) -> bool {
    players.into_iter().all(|p| {
        p.is_some_and(|s| {
            s.group_ready_supported
                && s.shared
                && s.session == session
                && !s.pending
                && s.fault.is_none()
                && s.revision == revision
                && s.position.paused == paused
        })
    })
}

impl Panel {
    pub(super) fn reload_updates(&mut self) {
        self.pending.clear();
        match installations::list() {
            Ok(list) => {
                for item in list {
                    match updates::Pending::load(&item) {
                        Ok(Some(p)) => {
                            self.pending.insert(item.id.clone(), (item, p));
                        }
                        Ok(None) => {}
                        Err(e) => self.message = format!("{} · {e:#}", item.name),
                    }
                }
            }
            Err(e) => self.message = format!("{e:#}"),
        }
    }
    fn agreed(&self, i: usize, session: &str, revision: u64, paused: bool) -> bool {
        confirmed(
            (0..self.items[i].players.len()).map(|j| self.live(i, j)),
            session,
            revision,
            paused,
        )
    }

    pub fn new(window: &mut Window, cx: &mut Context<Wizard>) -> Self {
        Self {
            restart_time: cx
                .new(|cx| InputState::new(window, cx).placeholder("22:30 or YYYY-MM-DD HH:MM")),
            pending: BTreeMap::new(),
            open: false,
            generation: 0,
            items: vec![],
            selected: None,
            expanded: None,
            samples: BTreeMap::new(),
            message: String::new(),
            password: cx.new(|cx| {
                InputState::new(window, cx)
                    .masked(true)
                    .placeholder("Transfer password · 12+ characters")
            }),
            rename: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Installation name")
                    .validate(|s, _| s.chars().count() <= 80)
            }),
            seek: cx.new(|cx| InputState::new(window, cx).placeholder("mm:ss")),
            manage: false,
            transfer: None,
            transferring: false,
            busy: false,
            updating: false,
            package: None,
            seeking: Default::default(),
        }
    }
    fn live(&self, i: usize, j: usize) -> Option<&Status> {
        self.samples.get(&(i, j))?.live()
    }
    fn leader(&self, i: usize) -> Option<(usize, &Status)> {
        let item = &self.items[i];
        item.players.iter().enumerate().find_map(|(j, p)| {
            let s = self.live(i, j)?;
            (s.leader.as_ref() == Some(&p.name)
                && s.shared
                && s.fault.is_none()
                && !s.session.is_empty())
            .then_some((j, s))
        })
    }
}
fn time(frame: i64, fps: f64) -> String {
    let sec = (frame as f64 / fps) as u64;
    format!("{:02}:{:02}", sec / 60, sec % 60)
}
fn parse_position(input: &str, item: &Installation) -> Option<u32> {
    let (minutes, seconds) = input.trim().split_once(':')?;
    let seconds = seconds.parse::<u32>().ok()?;
    let frame =
        ((minutes.parse::<u32>().ok()? as f64 * 60. + seconds as f64) * item.fps).round() as u32;
    (seconds < 60 && frame < item.frames).then_some(frame)
}
impl Wizard {
    pub(super) fn replace_setup(
        &mut self,
        item: Option<Installation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() || self.checking() {
            return;
        }
        let action = if item.is_some() {
            "Open setup"
        } else {
            "Start new setup"
        };
        let dialog = rfd::AsyncMessageDialog::new().set_parent(window)
            .set_title("Replace the current setup in the installer?")
            .set_description("Unsaved edits and card verification progress will be lost. Saved installations and written cards will stay as they are.")
            .set_buttons(rfd::MessageButtons::OkCancelCustom("Cancel".into(),action.into()));
        self.dialog_open = true;
        cx.notify();
        cx.spawn_in(window, async move |wizard, cx| {
            let approved = dialog.show().await == rfd::MessageDialogResult::Custom(action.into());
            let _ = cx.update(|window, cx| {
                let _ = wizard.update(cx, |w, cx| {
                    w.dialog_open = false;
                    if approved {
                        w.load_setup(item, window, cx);
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn load_setup(
        &mut self,
        item: Option<Installation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.dashboard.generation + 1;
        self.clear_resume();
        *self = Self::new(window, cx);
        self.dashboard.generation = generation;
        window.blur();
        let Some(item) = item else {
            return;
        };
        self.single_network = true;
        self.connection = if item.private {
            Connection::Private
        } else if let Some(ssid) = item.network.strip_prefix("Wi-Fi · ") {
            self.ssid
                .update(cx, |input, cx| input.set_value(ssid.to_owned(), window, cx));
            Connection::Wifi
        } else {
            Connection::Ethernet
        };
        self.install_name.update(cx, |input, cx| {
            input.set_value(item.name.clone(), window, cx)
        });
        self.players.clear();
        for (i, member) in item.players.iter().enumerate() {
            self.add_player(window, cx);
            let player = &self.players[i];
            player.name.update(cx, |input, cx| {
                input.set_value(member.name.clone(), window, cx)
            });
            if let Some(path) = item.setup.as_ref().and_then(|s| s.videos.get(i)) {
                self.check_video(VideoTarget::Player(player.id), path.clone(), cx);
            }
        }
        if let Some(setup) = &item.setup {
            self.country.update(cx, |input, cx| {
                input.set_value(setup.country.clone(), window, cx)
            });
            self.hidden = setup.hidden;
            if let Some(path) = setup.local_image.as_ref().filter(|p| p.is_file()) {
                self.local_images = true;
                self.bases
                    .insert(Board::Zero2w, Source::Local(path.clone()));
            }
            if let Some(dev) = &setup.developer {
                self.developer = true;
                self.verbose = dev.verbose;
                self.persistent = dev.persistent;
                self.public_key = dev.key.is_file().then(|| dev.key.clone());
            }
        }
        self.editing = Some(item);
    }

    pub(super) fn close_dashboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dashboard.open {
            self.dashboard.generation += 1;
            self.dashboard.open = false;
            self.dashboard
                .password
                .update(cx, |p, cx| p.set_value("", window, cx));
            cx.notify();
        }
    }
    pub(super) fn show_dashboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur();
        let d = &mut self.dashboard;
        d.open = true;
        d.selected = None;
        d.manage = false;
        d.transfer = None;
        d.transferring = false;
        d.message.clear();
        d.reload_updates();
        d.samples.clear();
        d.busy = false;
        d.generation += 1;
        d.password.update(cx, |p, cx| p.set_value("", window, cx));
        let generation = d.generation;
        d.items = installations::list().unwrap_or_else(|e| {
            d.message = format!("{e:#}");
            vec![]
        });
        for (i, item) in d.items.iter().cloned().enumerate() {
            cx.spawn(async move |wizard, cx| {
                let saved = item.clone();
                let key = match cx
                    .background_spawn(async move { saved.credentials() })
                    .await
                {
                    Ok(c) => c.key,
                    Err(e) => {
                        let _ = wizard.update(cx, |w, cx| {
                            if w.dashboard.generation == generation {
                                w.dashboard.message = format!("{} · {e:#}", item.name);
                                cx.notify()
                            }
                        });
                        return;
                    }
                };
                for (j, member) in item.players.iter().enumerate() {
                    let wizard = wizard.clone();
                    let (key, host, node) = (key.clone(), item.address(j), member.name.clone());
                    cx.spawn(async move |cx| {
                        while let Some(fast) = wizard
                            .read_with(cx, |w, _| {
                                (w.dashboard.generation == generation)
                                    .then_some(w.dashboard.selected == Some(i))
                            })
                            .ok()
                            .flatten()
                        {
                            let (addr, name, k) = (host.clone(), node.clone(), key.clone());
                            let result = cx
                                .background_spawn(async move {
                                    query(&addr, &name, &k, Command::Status, &Status::default())
                                })
                                .await;
                            if !wizard
                                .update(cx, |w, cx| {
                                    let d = &mut w.dashboard;
                                    if d.generation != generation {
                                        return false;
                                    }
                                    let saved = &mut d.items[i];
                                    if result.is_ok()
                                        && installations::now().saturating_sub(saved.seen) > 60
                                    {
                                        saved.seen = installations::now();
                                        let _ = saved.save();
                                    }
                                    d.samples
                                        .entry((i, j))
                                        .or_default()
                                        .observe(result, Instant::now());
                                    cx.notify();
                                    true
                                })
                                .unwrap_or(false)
                            {
                                break;
                            }
                            Timer::after(Duration::from_secs(if fast { 1 } else { 4 })).await;
                        }
                    })
                    .detach();
                }
            })
            .detach();
        }
        cx.notify();
    }
    // Run independently of navigation and dashboard polling. A sleeping Mac
    // must never start a missed installation at an arbitrary later time.
    pub(super) fn watch_updates(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |wizard, cx| {
            loop {
                Timer::after(Duration::from_secs(1)).await;
                if wizard.update(cx, |w, cx| w.run_due_update(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn run_due_update(&mut self, cx: &mut Context<Self>) {
        let d = &self.dashboard;
        if d.busy || d.transferring || self.busy() {
            return;
        }
        let now = chrono::Local::now().timestamp();
        let Some((id, timing)) = d
            .pending
            .iter()
            .filter(|(id, _)| !d.seeking.contains(*id))
            .find_map(|(id, (_, p))| {
                let timing = p.due(now);
                (timing != updates::Timing::Waiting).then(|| (id.clone(), timing))
            })
        else {
            return;
        };
        let d = &mut self.dashboard;
        if timing == updates::Timing::Missed {
            if let Some((item, p)) = d.pending.get(&id) {
                let message = format!(
                    "{} missed its restart window. The update is still staged. Choose a new time.",
                    item.name
                );
                match p.schedule(item, None) {
                    Ok(n) => {
                        d.pending.insert(id, (item.clone(), n));
                        d.message = message;
                    }
                    Err(e) => {
                        d.pending.remove(&id);
                        d.message = format!("{e:#}");
                    }
                }
                cx.notify();
            }
        } else {
            self.activate_update(id, true, cx);
        }
    }

    fn activate_update(&mut self, id: String, scheduled: bool, cx: &mut Context<Self>) {
        let d = &mut self.dashboard;
        if d.updating || d.busy || d.seeking.contains(&id) {
            return;
        }
        let Some((item, job)) = d.pending.get(&id).cloned() else {
            return;
        };
        // Consume the time once, even if preflight fails. Never auto-retry a reboot.
        let disarmed = match job.schedule(&item, None) {
            Ok(v) => v,
            Err(e) => {
                d.pending.remove(&id);
                d.message = format!("{e:#}");
                cx.notify();
                return;
            }
        };
        d.pending
            .insert(id.clone(), (item.clone(), disarmed.clone()));
        d.updating = true;
        d.message = format!("{} · Checking players…", item.name);
        cx.notify();
        let (tx, rx) = async_channel::unbounded();
        let name = item.name.clone();
        let version = job.version.clone();
        let task = cx.background_spawn(async move {
            let pending = if scheduled { &job } else { &disarmed };
            updates::activate(&item, pending, move |s| {
                let _ = tx.try_send(s);
            })
        });
        cx.spawn(async move |wizard, cx| {
            while let Ok(msg) = rx.recv().await {
                let _ = wizard.update(cx, |w, cx| {
                    w.dashboard.message = format!("{name} · {msg}");
                    cx.notify()
                });
            }
            let result = task.await;
            let _ = wizard.update(cx, |w, cx| {
                let d = &mut w.dashboard;
                d.updating = false;
                d.message = match result {
                    Ok(()) => {
                        d.pending.remove(&id);
                        format!(
                            "{name} · All players confirmed {version} and rejoined shared playback."
                        )
                    }
                    Err(e) => format!("{name} · {e:#}"),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn pending_action(
        &mut self,
        i: usize,
        action: PendingAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = &mut self.dashboard;
        let id = d.items[i].id.clone();
        let Some((item, p)) = d.pending.get(&id).cloned() else {
            return;
        };
        if d.updating || d.busy || d.seeking.contains(&id) {
            return;
        }
        let mut at = None;
        let (title, detail, button) = match action {
            PendingAction::Now => (
                format!("{} now?", p.action()),
                "Playback will stop and restart in a new session. Keep this Mac connected until all players confirm.",
                p.action(),
            ),
            PendingAction::Schedule => {
                let input = d.restart_time.read(cx).value();
                let time = match updates::schedule_time(&input, chrono::Local::now()) {
                    Ok(t) => t,
                    Err(e) => {
                        d.message = e.to_string();
                        cx.notify();
                        return;
                    }
                };
                at = Some(time);
                (
                    format!("{} on {}?", p.action(), updates::display_time(time)),
                    "Keep Video Sync Installer open and this Mac awake and connected to the players. A missed time leaves the update staged.",
                    "Schedule",
                )
            }
            PendingAction::Cancel => (
                String::from("Cancel scheduled restart?"),
                "The verified update will stay staged for later.",
                "Cancel schedule",
            ),
            PendingAction::Discard => (
                String::from("Forget this staged update?"),
                "Playback will continue on the current release. Staging a new update will replace the inactive files.",
                "Forget update",
            ),
        };
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            &title,
            Some(detail),
            &["Back", button],
            cx,
        );
        cx.spawn(async move |wizard, cx| {
            if answer.await.ok() != Some(1) {
                return;
            }
            let _ = wizard.update(cx, |w, cx| {
                let d = &mut w.dashboard;
                if d.updating || d.pending.get(&id).is_none_or(|(_, current)| current != &p) {
                    return;
                }
                if matches!(action, PendingAction::Now) {
                    w.activate_update(id, false, cx);
                    return;
                }
                let result = (|| -> anyhow::Result<()> {
                    if matches!(action, PendingAction::Discard) {
                        p.discard()?;
                        d.pending.remove(&id);
                    } else {
                        anyhow::ensure!(
                            at.is_none_or(|t| t > chrono::Local::now().timestamp()),
                            "Choose a new future time."
                        );
                        let next = p.schedule(&item, at)?;
                        d.pending.insert(id, (item, next));
                    }
                    Ok(())
                })();
                d.message = result.err().map(|e| format!("{e:#}")).unwrap_or_default();
                cx.notify();
            });
        })
        .detach();
    }

    fn pending_card(&self, i: usize, p: &updates::Pending, cx: &Context<Self>) -> Div {
        let d = &self.dashboard;
        let id = &d.items[i].id;
        let disabled = d.updating || d.busy || d.seeking.contains(id);
        let action = |name: &'static str, title: &'static str, a: PendingAction| {
            Button::new(name)
                .outline()
                .label(title)
                .disabled(disabled)
                .on_click(cx.listener(move |w, _, window, cx| w.pending_action(i, a, window, cx)))
        };
        let required = if p.kind == video_sync::ota::Kind::System {
            "Reboot required"
        } else {
            "Playback restart required"
        };
        let status = if let Some(at) = p.at {
            format!(
                "Scheduled for {}. Keep this app open and the Mac awake and connected.",
                updates::display_time(at)
            )
        } else {
            "Playback continues until you restart. Enter a local time (24-hour) for the next occurrence, or include a date.".to_owned()
        };
        let schedule = if p.at.is_some() {
            "Change time…"
        } else {
            "Schedule…"
        };
        card(cx)
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .child(label(format!("Version {} staged · {required}", p.version)))
                    .child(div().flex_1())
                    .child(action("discard-update", "Forget…", PendingAction::Discard).ghost())
                    .child(action("activate-update", p.action(), PendingAction::Now).primary()),
            )
            .child(muted(cx).child(status))
            .child(
                row()
                    .flex_wrap()
                    .child(div().w(px(235.)).child(Input::new(&d.restart_time)))
                    .child(action("schedule-update", schedule, PendingAction::Schedule))
                    .when(p.at.is_some(), |v| {
                        v.child(
                            action(
                                "cancel-update-time",
                                "Cancel schedule",
                                PendingAction::Cancel,
                            )
                            .ghost(),
                        )
                    }),
            )
    }

    fn software(
        &mut self,
        i: usize,
        kind: Option<video_sync::ota::Kind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let d = &mut self.dashboard;
        if d.updating || d.busy || d.selected != Some(i) {
            return;
        }
        let item = d.items[i].clone();
        let package = d.package.clone();
        let local = kind.is_none() && !crate::downloads::configured();
        let dialog = local.then(|| {
            rfd::AsyncFileDialog::new()
                .set_parent(window)
                .set_title("Choose signed release.json beside sdcard.img")
                .add_filter("Signed release", &["json"])
        });
        let prompt=kind.zip(package.as_ref()).map(|(kind,p)|{
            let action=if kind==video_sync::ota::Kind::Player {"restart playback"} else {"reboot the players"};
            let detail=format!("Transfers are capped at 768 KiB/s. Once verified, choose when to {action} to apply the update.");
            window.prompt(gpui::PromptLevel::Info, &format!("Stage {} on all players?",p.version),
                Some(&detail), &["Cancel","Stage update"],cx)
        });
        d.updating = true;
        d.message.clear();
        cx.notify();
        cx.spawn_in(window, async move |wizard, cx| {
            let mut cancelled = false;
            let file = if let Some(dialog) = dialog {
                let f = dialog.pick_file().await;
                cancelled = f.is_none();
                f.map(|f| f.path().to_owned())
            } else {
                None
            };
            if let Some(prompt) = prompt {
                cancelled = prompt.await.ok() != Some(1);
            }
            let (tx, rx) = async_channel::unbounded();
            let job = cx.background_spawn(async move {
                let progress = move |s| {
                    let _ = tx.try_send(s);
                };
                if cancelled {
                    return Ok::<_, anyhow::Error>((package, String::new()));
                }
                if let Some(k) = kind {
                    let p = package.ok_or_else(|| anyhow::anyhow!("Check for updates first"))?;
                    crate::updates::stage(&item, &p, k, progress)?;
                    Ok((
                        None,
                        format!("Version {} verified. Choose when to restart.", p.version),
                    ))
                } else {
                    let p = crate::updates::prepare(file, progress)?;
                    Ok((Some(p), String::new()))
                }
            });
            while let Ok(s) = rx.recv().await {
                let _ = cx.update(|_, cx| {
                    wizard.update(cx, |w, cx| {
                        w.dashboard.message = s;
                        cx.notify()
                    })
                });
            }
            let result = job.await;
            let _ = cx.update(|_, cx| {
                wizard.update(cx, |w, cx| {
                    let d = &mut w.dashboard;
                    d.updating = false;
                    match result {
                        Ok((package, message)) => {
                            d.reload_updates();
                            d.package = package;
                            d.message = message;
                        }
                        Err(e) => d.message = format!("{e:#}"),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
    fn control(&mut self, cmd: Command, cx: &mut Context<Self>) {
        let d = &mut self.dashboard;
        let Some(i) = d.selected else { return };
        let Some((j, status)) = d.leader(i) else {
            return;
        };
        let seeking = matches!(cmd, Command::Seek(_));
        let group = matches!(cmd, Command::Play | Command::Pause | Command::Seek(_));
        if status.pending
            || d.busy
            || d.updating
            || d.seeking.contains(&d.items[i].id)
            || (group && !d.agreed(i, &status.session, status.revision, status.position.paused))
        {
            return;
        }
        let session = status.session.clone();
        let revision = status.revision + 1;
        let status = status.clone();
        let item = d.items[i].clone();
        let generation = d.generation;
        let id = item.id.clone();
        if seeking {
            d.seeking.insert(id.clone());
        }
        d.busy = true;
        d.message = if seeking {
            "Seeking… Waiting for every player to reach the requested frame."
        } else if group {
            "Waiting for every player to agree…"
        } else {
            "Sending command…"
        }
        .into();
        cx.notify();
        cx.spawn(async move |wizard, cx| {
            let result = cx
                .background_spawn(async move {
                    let key = item.credentials()?.key;
                    if let Command::Seek(frame) = cmd {
                        let players = item.players.iter().enumerate()
                            .map(|(index, p)| (item.address(index), p.name.clone()))
                            .collect::<Vec<_>>();
                        return video_sync::dashboard::seek_group(&players, &key, &status, frame);
                    }
                    query(
                        &item.address(j),
                        &item.players[j].name,
                        &key,
                        cmd,
                        &status,
                    )
                })
                .await;
            if seeking {
                let _ = wizard.update(cx, |w, cx| {
                    w.dashboard.seeking.remove(&id);
                    cx.notify();
                });
            }
            // Keep controls locked until the panel's own polls catch up.
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let waiting = wizard
                    .update(cx, |w, cx| {
                        let d = &mut w.dashboard;
                        if d.generation != generation || d.selected != Some(i) {
                            return false;
                        }
                        let (busy, message) = match &result {
                            Err(e) if seeking => (false, format!("Seek interrupted. {e:#}. Check the players. If paused, use Play all to resume.")),
                            Err(e) => (false, format!("Could not confirm command. {e:#}")),
                            Ok(done) if seeking && d.agreed(i, &session, done.revision, done.position.paused) => (false, String::new()),
                            Ok(_)
                                if group && !seeking
                                    && d.agreed(i, &session, revision, cmd == Command::Pause) =>
                            {
                                (false, String::new())
                            }
                            Ok(_)
                                if !group
                                    && d.leader(i).is_some_and(|(_, s)| {
                                        s.session == session && s.revision >= revision && !s.pending
                                    }) =>
                            {
                                (false, String::new())
                            }
                            Ok(_) if Instant::now() >= deadline => (
                                false,
                                "Couldn’t confirm playback. Check the players before retrying."
                                    .into(),
                            ),
                            Ok(_) if seeking => (true, "Seeking… Confirming playback.".into()),
                            Ok(_) => (true, "Waiting for playback confirmation…".into()),
                        };
                        if d.busy != busy || d.message != message {
                            d.busy = busy;
                            d.message = message;
                            cx.notify();
                        }
                        busy
                    })
                    .unwrap_or(false);
                if !waiting {
                    break;
                }
                Timer::after(Duration::from_millis(100)).await;
            }
        })
        .detach();
    }
    fn join_install(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let item = self.dashboard.items[i].clone();
        let answer=window.prompt(gpui::PromptLevel::Info,"Join private Wi-Fi?",Some("Stay near the players. This may disconnect your Mac from Wi-Fi and the internet. Rejoin your usual network from the Wi-Fi menu afterwards."),&["Cancel","Join"],cx);
        let generation = self.dashboard.generation;
        cx.spawn_in(window, async move |wizard, cx| {
            if answer.await.ok() != Some(1) {
                return;
            }
            let result = match wifi_test::request_wifi_access().await {
                Err(e) => Err(anyhow::anyhow!(e)),
                Ok(()) => {
                    cx.background_spawn(async move {
                        let prefix = std::ffi::CString::new(format!("vs-{}-", item.id))?;
                        let key =
                            std::ffi::CString::new(item.credentials()?.wifi.unwrap_or_default())?;
                        unsafe extern "C" {
                            fn join_private(
                                prefix: *const std::ffi::c_char,
                                password: *const std::ffi::c_char,
                            ) -> i32;
                        }
                        // SAFETY: Both strings remain allocated during the call.
                        wifi_test::join_result(unsafe {
                            join_private(prefix.as_ptr(), key.as_ptr())
                        })
                        .map_err(anyhow::Error::msg)
                    })
                    .await
                }
            };
            let _ = wizard.update(cx, |w, cx| {
                if w.dashboard.generation == generation {
                    w.dashboard.message = result
                        .map(|_| "Joined. Waiting for the players…".into())
                        .unwrap_or_else(|e| format!("{e:#}"));
                    cx.notify()
                }
            });
        })
        .detach();
    }
    fn transfer_button(&self, action: Transfer, cx: &Context<Self>) -> Button {
        let (id, title) = match action {
            Transfer::Import => ("import", "Import…"),
            Transfer::Export
                if self.dashboard.selected.is_none() && self.dashboard.items.len() > 1 =>
            {
                ("export", "Export all…")
            }
            Transfer::Export => ("export", "Export…"),
        };
        Button::new(id)
            .outline()
            .label(title)
            .disabled(self.dashboard.updating)
            .on_click(cx.listener(move |w, _, _, cx| {
                let d = &mut w.dashboard;
                d.manage = false;
                d.message.clear();
                d.transfer = Some(action);
                cx.notify();
            }))
    }

    fn transfer(&mut self, action: Transfer, window: &mut Window, cx: &mut Context<Self>) {
        let d = &mut self.dashboard;
        if d.transferring {
            return;
        }
        let password = d.password.read(cx).value().to_string();
        if password.chars().count() < 12 {
            d.message = "Use a transfer password of at least 12 characters.".into();
            cx.notify();
            return;
        }
        let items = match (action, d.selected) {
            (Transfer::Export, Some(i)) => vec![d.items[i].clone()],
            (Transfer::Export, None) => d.items.clone(),
            _ => vec![],
        };
        let dialog = rfd::AsyncFileDialog::new()
            .set_parent(window)
            .add_filter("Video Sync installation", &["vsync"]);
        let generation = d.generation;
        d.transferring = true;
        d.message.clear();
        cx.notify();
        cx.spawn_in(window, async move |wizard, cx| {
            let file = match action {
                Transfer::Export => {
                    let name = if items.len() == 1 {
                        format!("Installation-{}.vsync", items[0].id)
                    } else {
                        "Installations.vsync".into()
                    };
                    dialog.set_file_name(name).save_file().await
                }
                Transfer::Import => dialog.pick_file().await,
            };
            let result = if let Some(file) = file {
                Some(
                    cx.background_spawn(async move {
                        match action {
                            Transfer::Export => {
                                installations::export(&items, file.path(), &password)
                            }
                            Transfer::Import => installations::import(file.path(), &password),
                        }
                    })
                    .await,
                )
            } else {
                None
            };
            let _ = cx.update(|window, cx| {
                let _ = wizard.update(cx, |w, cx| {
                    if w.dashboard.generation != generation {
                        return;
                    }
                    w.dashboard.transferring = false;
                    match result {
                        Some(Ok(message)) => {
                            if action == Transfer::Import {
                                w.show_dashboard(window, cx);
                            } else {
                                w.dashboard.transfer = None;
                                w.dashboard
                                    .password
                                    .update(cx, |p, cx| p.set_value("", window, cx));
                            }
                            if w.dashboard.message.is_empty() {
                                w.dashboard.message = message;
                            }
                        }
                        Some(Err(e)) => w.dashboard.message = format!("{e:#}"),
                        None => {}
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
    fn forget(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let item = self.dashboard.items[i].clone();
        let answer=window.prompt(gpui::PromptLevel::Warning,"Forget this installation?",Some("Removes access from this Mac. Export a backup first or you may need to rewrite the cards. Playback continues."),&["Cancel","Forget"],cx);
        cx.spawn_in(window, async move |wizard, cx| {
            if answer.await.ok() != Some(1) {
                return;
            }
            let result = cx.background_spawn(async move { item.forget() }).await;
            let _ = cx.update(|window, cx| {
                let _ = wizard.update(cx, |w, cx| {
                    match result {
                        Ok(()) => w.show_dashboard(window, cx),
                        Err(e) => w.dashboard.message = format!("{e:#}"),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
    pub(super) fn dashboard_view(&self, cx: &Context<Self>) -> Div {
        let d = &self.dashboard;
        let header = |name: String| div().text_2xl().font_weight(FontWeight::BOLD).child(name);
        let mut page = column()
            .max_w(px(880.))
            .mx_auto()
            .p_6()
            .gap_4()
            .when(!d.message.is_empty(), |v| {
                v.child(card(cx).child(d.message.clone()))
            });
        if let Some(action) = d.transfer {
            return page.child(self.transfer_form(action, cx));
        }
        if let Some(i) = d.selected {
            let item = &d.items[i];
            let total = item.players.len();
            let online = (0..total).filter(|j| d.live(i, *j).is_some()).count();
            let leader = d.leader(i);
            let active = leader.map(|(_, s)| s);
            let seeking = d.seeking.contains(&item.id);
            let disabled = d.updating || seeking || d.busy || active.is_none_or(|s| s.pending);
            page = page
                .child(
                    row()
                        .flex_wrap()
                        .child(
                            Button::new("back")
                                .ghost()
                                .label("‹  Installations")
                                .disabled(d.updating)
                                .on_click(cx.listener(|w, _, win, cx| w.show_dashboard(win, cx))),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("replay")
                                .outline()
                                .label("Edit or reflash…")
                                .disabled(
                                    d.updating
                                        || d.busy
                                        || seeking
                                        || self.busy()
                                        || self.checking(),
                                )
                                .on_click(cx.listener(move |w, _, window, cx| {
                                    w.replace_setup(Some(w.dashboard.items[i].clone()), window, cx);
                                })),
                        )
                        .child(self.transfer_button(Transfer::Export, cx))
                        .child(
                            Button::new("manage")
                                .outline()
                                .label("Manage")
                                .disabled(d.updating)
                                .on_click(cx.listener(|w, _, _, cx| {
                                    let d = &mut w.dashboard;
                                    d.manage = !d.manage;
                                    cx.notify()
                                })),
                        ),
                )
                .child(header(item.name.clone()))
                .child(muted(cx).child(format!(
                    "{}   ·   {online} of {total} connected   ·   {:.2} fps",
                    item.network, item.fps
                )))
                .when_some(d.pending.get(&item.id), |v, (_, p)| {
                    v.child(self.pending_card(i, p, cx))
                })
                .when(!d.pending.contains_key(&item.id), |v| {
                    v.child(
                        card(cx).child(
                            row()
                                .flex_wrap()
                                .child(label("Software"))
                                .child(div().flex_1())
                                .child(
                                    Button::new("updates")
                                        .outline()
                                        .label(if crate::downloads::configured() {
                                            "Check for updates"
                                        } else {
                                            "Choose signed update…"
                                        })
                                        .disabled(d.updating || d.busy || seeking)
                                        .on_click(cx.listener(move |w, _, win, cx| {
                                            w.software(i, None, win, cx)
                                        })),
                                )
                                .when_some(d.package.as_ref(), |v, p| {
                                    let player_current = (0..total).all(|j| {
                                        d.live(i, j).is_some_and(|s| s.version == p.version)
                                    });
                                    let current = player_current
                                        && (0..total).all(|j| {
                                            d.live(i, j).is_some_and(|s| {
                                                s.system_version.as_ref() == Some(&p.version)
                                            })
                                        });
                                    v.child(muted(cx).child(if current {
                                        format!("{} · Up to date", p.version)
                                    } else {
                                        format!("Version {}", p.version)
                                    }))
                                    .when(!current, |v| {
                                        v.child(
                                            Button::new("install-player")
                                                .outline()
                                                .label("Stage player app")
                                                .disabled(
                                                    player_current || disabled || online != total,
                                                )
                                                .on_click(cx.listener(move |w, _, win, cx| {
                                                    w.software(
                                                        i,
                                                        Some(video_sync::ota::Kind::Player),
                                                        win,
                                                        cx,
                                                    )
                                                })),
                                        )
                                        .child(
                                            Button::new("install-system")
                                                .primary()
                                                .label("Stage system")
                                                .disabled(disabled || online != total)
                                                .on_click(cx.listener(move |w, _, win, cx| {
                                                    w.software(
                                                        i,
                                                        Some(video_sync::ota::Kind::System),
                                                        win,
                                                        cx,
                                                    )
                                                })),
                                        )
                                    })
                                }),
                        ),
                    )
                })
                .when(d.manage && !d.updating, |v| {
                    v.child(
                        card(cx)
                            .child(label(format!("Installation · {}", item.id)))
                            .child(
                                row()
                                    .child(div().flex_1().child(Input::new(&d.rename)))
                                    .child(
                                        Button::new("rename").outline().label("Rename").on_click(
                                            cx.listener(move |w, _, _, cx| {
                                                let d = &mut w.dashboard;
                                                let name =
                                                    d.rename.read(cx).value().trim().to_owned();
                                                if !name.is_empty() {
                                                    let mut updated = d.items[i].clone();
                                                    updated.name = name;
                                                    match updated.save() {
                                                        Ok(()) => {
                                                            d.items[i] = updated;
                                                            d.manage = false
                                                        }
                                                        Err(e) => d.message = e.to_string(),
                                                    }
                                                }
                                                cx.notify()
                                            }),
                                        ),
                                    ),
                            )
                            .child(row().flex_wrap().child(
                                Button::new("forget").ghost().label("Forget…").on_click(
                                    cx.listener(move |w, _, win, cx| w.forget(i, win, cx)),
                                ),
                            )),
                    )
                });
            if let Some(s) = active {
                let frame = s.position.frame.rem_euclid(item.frames as i64);
                let paused = s.position.paused;
                let muted_audio = s.position.muted;
                let mut playback = card(cx)
                    .child(
                        row()
                            .flex_wrap()
                            .child(div().text_lg().font_weight(FontWeight::BOLD).child(
                                if seeking {
                                    "Seeking…"
                                } else if d.busy || s.pending {
                                    "Updating…"
                                } else if paused {
                                    "Paused"
                                } else {
                                    "Playing"
                                },
                            ))
                            .child(div().flex_1())
                            .child(
                                Button::new("toggle")
                                    .primary()
                                    .label(if paused { "Play all" } else { "Pause all" })
                                    .disabled(
                                        disabled || !d.agreed(i, &s.session, s.revision, paused),
                                    )
                                    .on_click(cx.listener(move |w, _, _, cx| {
                                        w.control(
                                            if paused {
                                                Command::Play
                                            } else {
                                                Command::Pause
                                            },
                                            cx,
                                        )
                                    })),
                            ),
                    )
                    .child(Progress::new().value(100. * frame as f32 / item.frames as f32))
                    .child(
                        row()
                            .flex_wrap()
                            .child(label(format!(
                                "{} / {}",
                                time(frame, item.fps),
                                time(item.frames.into(), item.fps)
                            )))
                            .child(div().flex_1())
                            .child(
                                Button::new("restart")
                                    .outline()
                                    .label("Restart")
                                    .disabled(disabled)
                                    .on_click(
                                        cx.listener(|w, _, _, cx| w.control(Command::Restart, cx)),
                                    ),
                            )
                            .child(
                                Button::new("mute")
                                    .outline()
                                    .label(if muted_audio { "Unmute" } else { "Mute" })
                                    .disabled(disabled)
                                    .on_click(cx.listener(move |w, _, _, cx| {
                                        w.control(Command::Mute(!muted_audio), cx)
                                    })),
                            )
                            .child(div().w(px(86.)).child(Input::new(&d.seek)))
                            .child(
                                Button::new("seek")
                                    .outline()
                                    .label("Seek")
                                    .disabled(
                                        disabled || !d.agreed(i, &s.session, s.revision, paused),
                                    )
                                    .on_click(cx.listener(move |w, _, _, cx| {
                                        if let Some(frame) = parse_position(
                                            &w.dashboard.seek.read(cx).value(),
                                            &w.dashboard.items[i],
                                        ) {
                                            w.control(Command::Seek(frame), cx)
                                        } else {
                                            w.dashboard.message =
                                                "Enter a position within the video in mm:ss."
                                                    .into();
                                            cx.notify()
                                        }
                                    })),
                            ),
                    );
                if (0..total).any(|j| d.live(i, j).is_some_and(|p| !p.group_ready_supported)) {
                    playback = playback
                        .child(muted(cx).child(
                            "Update every player to use synchronized play, pause and seek.",
                        ));
                } else if online != total
                    || (0..total).any(|j| {
                        d.live(i, j).is_none_or(|p| {
                            !p.shared || p.session != s.session || p.revision != s.revision
                        })
                    })
                {
                    playback=playback.child(muted(cx).child("Play, pause and seek require all players to be connected and on the same timeline."));
                }
                page = page.child(playback);
            } else {
                let help = if item.private {
                    "Join the installation’s private Wi-Fi while near the players."
                } else if item.network == "Ethernet" {
                    "Connect to the same router or plug this Mac into the players’ Ethernet switch. Allow time for automatic addressing."
                } else {
                    "Connect to the players’ local network and check Local Network access in System Settings."
                };
                page = page.child(
                    card(cx)
                        .child(label("Waiting for the playback leader"))
                        .child(muted(cx).child(help))
                        .when(item.private, |v| v.child(self.join_button(i, cx))),
                );
            }
            page.child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child("Players"),
            )
            .children((0..total).map(|j| self.health_card(i, j, cx)))
        } else {
            let empty =
                "Choose Save to Dashboard on Review, or import an access file from another Mac.";
            let legacy = row()
                .flex_wrap()
                .child(self.legacy_button(cx))
                .child(muted(cx).child("For older players with Developer Mode enabled."));
            page.child(
                row()
                    .flex_wrap()
                    .child(header("Installations".into()))
                    .child(div().flex_1())
                    .when(!d.items.is_empty(), |v| {
                        v.child(self.transfer_button(Transfer::Export, cx))
                    })
                    .child(self.transfer_button(Transfer::Import, cx)),
            )
            .child(muted(cx).child("Saved on this Mac"))
            .when(d.items.is_empty(), |v| {
                v.child(
                    card(cx)
                        .child(label("No saved installations yet"))
                        .child(muted(cx).child(empty)),
                )
            })
            .children((0..d.items.len()).map(|i| self.installation_card(i, cx)))
            .child(legacy)
        }
    }

    fn health_card(&self, i: usize, j: usize, cx: &Context<Self>) -> Div {
        let d = &self.dashboard;
        let item = &d.items[i];
        let p = &item.players[j];
        let sample = d.samples.get(&(i, j));
        let live = d.live(i, j);
        let warning = sample.and_then(Sample::warning);
        let (text, color) = match live {
            None => ("Unreachable", 0x888888),
            Some(s) if s.fault.is_some() && warning.is_some() => ("Error", 0xe14949),
            Some(_) if warning.is_some() => ("Warning", 0xd58a12),
            Some(s) if s.fault.is_some() => ("Waiting", 0x888888),
            Some(s) if !s.shared => ("Independent", 0x888888),
            _ => ("Healthy", 0x28a158),
        };
        let open = d.expanded == Some(j);
        let result = card(cx)
            .child(
                row()
                    .flex_wrap()
                    .when_some(item.preview(j).filter(|p| p.exists()), |v, path| {
                        v.child(img(path).w(px(88.)).h(px(50.)).rounded_md())
                    })
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(110.))
                            .child(label(p.name.clone()))
                            .child(muted(cx).truncate().child(p.video.clone())),
                    )
                    .child(
                        row()
                            .gap_1()
                            .child(div().rounded_full().bg(rgb(color)).size(px(9.)))
                            .child(label(text)),
                    )
                    .when_some(live, |v, s| {
                        v.child(muted(cx).child(if s.fault.is_some() {
                            "—"
                        } else if s.position.paused {
                            "Paused"
                        } else {
                            "Playing"
                        }))
                        .child(muted(cx).child(format!("v{} · {} dropped", s.version, s.dropped)))
                    })
                    .child(
                        Button::new(("details", j))
                            .ghost()
                            .label(if open { "Hide" } else { "Details" })
                            .on_click(cx.listener(move |w, _, _, cx| {
                                w.dashboard.expanded = (!open).then_some(j);
                                cx.notify()
                            })),
                    ),
            )
            .when_some(warning, |v, msg| v.child(label(msg.to_owned())));
        if !open {
            return result;
        }
        let details =
            result.child(muted(cx).child(format!("{}   ·   {}", p.board, item.address(j))));
        let Some(s) = live else {
            let message = sample.map_or_else(
                || "Connecting…".to_string(),
                |sample| {
                    let last = sample
                        .seen
                        .map(|t| format!("Last seen {}s ago", t.elapsed().as_secs()))
                        .unwrap_or_default();
                    format!("{}  {}", sample.error, last)
                },
            );
            return details.child(muted(cx).child(message));
        };
        let mut hardware = vec![
            format!("Uptime {:.0} min", s.uptime / 60.),
            format!("Player {}", s.version),
            format!("HDMI {}", s.hdmi.as_deref().unwrap_or("unknown")),
        ];
        if let Some(cpu) = sample.and_then(|sample| sample.cpu) {
            hardware.push(format!("CPU {cpu:.0}%"));
        }
        if let Some(t) = s.temperature {
            hardware.push(format!("{t:.1} °C"));
        }
        if let Some(m) = s.memory_mb {
            hardware.push(format!("{m} MiB available"));
        }
        if let Some(m) = s.signal {
            hardware.push(format!("{m} dBm"));
        }
        let frames = i64::from(item.frames);
        let timing = format!(
            "Leader {}   ·   Frame {}   ·   Loop {}   ·   Last sync {:.1}s ago   ·   RTT {:.1} ms",
            s.leader.as_deref().unwrap_or("—"),
            s.position.frame.rem_euclid(frames),
            1 + s.position.frame.div_euclid(frames),
            s.age,
            s.rtt
        );
        let delivery = format!(
            "Frame delivery {:.1} ms   ·   Clock mapping {:+.1} ms",
            s.delivery_ms, s.offset_ms
        );
        details
            .child(muted(cx).child(hardware.join("   ·   ")))
            .when(s.shared, |v| {
                v.child(muted(cx).child(timing))
                    .child(muted(cx).child(delivery))
            })
    }
    fn installation_card(&self, i: usize, cx: &Context<Self>) -> Div {
        let d = &self.dashboard;
        let item = &d.items[i];
        let online = (0..item.players.len())
            .filter(|j| d.live(i, *j).is_some())
            .count();
        let status = if let Some((_, p)) = d.pending.get(&item.id) {
            if let Some(at) = p.at {
                format!("{} · {}", p.action(), updates::display_time(at))
            } else {
                format!("{} staged", p.version)
            }
        } else if online > 0 {
            format!("{online} connected")
        } else if item.seen > 0 {
            format!(
                "Last seen {} min ago",
                installations::now().saturating_sub(item.seen) / 60
            )
        } else {
            "Not connected".into()
        };
        card(cx)
            .child(
                row()
                    .flex_wrap()
                    .child(
                        column()
                            .flex_1()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.name.clone()),
                            )
                            .child(muted(cx).child(format!(
                                "{}   ·   {} players",
                                item.network,
                                item.players.len()
                            )))
                            .child(
                                row()
                                    .gap_1()
                                    .child(
                                        div().size(px(9.)).rounded_full().bg(rgb(if online > 0 {
                                            0x28a158
                                        } else {
                                            0x888888
                                        })),
                                    )
                                    .child(muted(cx).child(status)),
                            ),
                    )
                    .when(item.private && online == 0, |v| {
                        v.child(self.join_button(i, cx))
                    })
                    .child(
                        Button::new(("open", i))
                            .primary()
                            .label("Open")
                            .on_click(cx.listener(move |w, _, window, cx| {
                                let d = &mut w.dashboard;
                                d.selected = Some(i);
                                d.restart_time
                                    .update(cx, |input, cx| input.set_value("", window, cx));
                                d.message.clear();
                                d.expanded = None;
                                let name = d.items[i].name.clone();
                                d.rename.update(cx, |p, cx| p.set_value(name, window, cx));
                                d.seek.update(cx, |p, cx| p.set_value("", window, cx));
                                cx.notify();
                            })),
                    ),
            )
            .when(item.private && online == 0, |v| {
                v.child(muted(cx).child("Joining may disconnect this Mac from its current Wi-Fi."))
            })
    }
    fn transfer_form(&self, action: Transfer, cx: &Context<Self>) -> Div {
        let d = &self.dashboard;
        let (title, hint, button) = match action {
            Transfer::Export => {
                let target = match d.selected {
                    Some(i) => d.items[i].name.clone(),
                    None if d.items.len() == 1 => d.items[0].name.clone(),
                    None => format!("all {} installations", d.items.len()),
                };
                (
                    format!("Export dashboard access for {target}"),
                    "Create a password for the encrypted .vsync file. It includes player details and access keys, including private Wi-Fi keys. Videos and local setup files stay on this Mac.",
                    "Save .vsync file…",
                )
            }
            Transfer::Import => (
                "Import dashboard access".into(),
                "Enter the password used to export the .vsync file on the other Mac. Existing installations stay unchanged. Connect to the players’ network to see live status.",
                "Choose .vsync file…",
            ),
        };
        let warning = "Anyone with the file and password can control playback. Share the password separately.";
        card(cx)
            .child(label(title))
            .child(muted(cx).child(hint))
            .child(Input::new(&d.password).disabled(d.transferring))
            .child(muted(cx).child(warning))
            .child(
                row()
                    .child(
                        Button::new("choose")
                            .primary()
                            .label(if d.transferring {
                                "Please wait…"
                            } else {
                                button
                            })
                            .disabled(d.transferring)
                            .on_click(
                                cx.listener(move |w, _, win, cx| w.transfer(action, win, cx)),
                            ),
                    )
                    .child(
                        Button::new("cancel-transfer")
                            .ghost()
                            .label("Cancel")
                            .disabled(d.transferring)
                            .on_click(cx.listener(|w, _, win, cx| {
                                let d = &mut w.dashboard;
                                d.transfer = None;
                                d.message.clear();
                                d.password.update(cx, |p, cx| p.set_value("", win, cx));
                                cx.notify();
                            })),
                    ),
            )
    }
    fn join_button(&self, i: usize, cx: &Context<Self>) -> Button {
        Button::new(("join", i))
            .outline()
            .label("Join network…")
            .on_click(cx.listener(move |w, _, win, cx| w.join_install(i, win, cx)))
    }
}

#[test]
fn sustained_drop_warning_clears_after_recovery() {
    let start = Instant::now() - Duration::from_secs(20);
    let mut sample = Sample::default();
    let status = |dropped| Status {
        shared: true,
        dropped,
        ..Default::default()
    };
    sample.observe(Ok(status(50)), start);
    assert!(sample.warning().is_none());
    sample.observe(Ok(status(51)), start);
    sample.observe(Ok(status(52)), Instant::now());
    assert!(sample.warning().is_some());
    sample.observe(Ok(status(52)), Instant::now());
    assert!(sample.warning().is_none());
    sample.observe(Err(anyhow::anyhow!("offline")), Instant::now());
    assert!(sample.live().is_none());
}

#[test]
fn group_controls_wait_for_all_players_to_confirm_the_new_state() {
    let mut done = Status {
        group_ready_supported: true,
        shared: true,
        revision: 3,
        session: "current".into(),
        ..Default::default()
    };
    done.position.paused = true;
    let complete =
        |other: Option<&Status>| confirmed([Some(&done), other].into_iter(), "current", 3, true);
    assert!(!complete(None));
    let mut other = done.clone();
    other.revision = 2;
    assert!(!complete(Some(&other)));
    other.revision = 3;
    other.pending = true;
    assert!(!complete(Some(&other)));
    other.pending = false;
    other.position.paused = false;
    assert!(!complete(Some(&other)));
    other.position.paused = true;
    assert!(complete(Some(&other)));
    other.group_ready_supported = false;
    assert!(!complete(Some(&other)));
    other.group_ready_supported = true;
    other.session = "old".into();
    assert!(!complete(Some(&other)));
}
