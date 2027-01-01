mod dashboard;
mod monitor;
mod resume;
mod view;
mod wifi_test;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, AppContext, Context, Entity, ScrollHandle, Window, point, px};
use gpui_component::input::{InputEvent, InputState};
use video_sync::media::FrameScanProgress;

use crate::{
    downloads,
    flash::{self, Card},
    image::{Board, Source},
    provision::{self, Clip, ExportRequest, ExportResult, Network, Player, Wifi},
};

fn default_player_name(index: usize) -> String {
    match b"abcdefghijklmnopqrstuvwxyz".get(index) {
        Some(&letter) => format!("video-{}", char::from(letter)),
        None => format!("video-{}", index + 1),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Players,
    Network,
    Files,
    Review,
    Write,
}

#[derive(Clone, Copy, PartialEq)]
enum Output {
    Cards,
    Files,
}

enum Prepared {
    Cards(Arc<provision::Batch>),
    Files(ExportResult, Arc<provision::Batch>),
}

struct PlayerDraft {
    id: usize,
    name: Entity<InputState>,
    board: Board,
    video: Option<Video>,
}

const DIAGNOSTIC: &str = "bunny-diagnostic-120s.mp4";

fn diagnostic_path(executable: &Path) -> PathBuf {
    match executable.parent() {
        Some(dir) if dir.ends_with("Contents/MacOS") => {
            dir.parent().unwrap().join("Resources").join(DIAGNOSTIC)
        }
        _ => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join(DIAGNOSTIC),
    }
}

#[derive(Clone, Copy)]
enum VideoTarget {
    Player(usize),
    Diagnostic,
}

struct Video {
    path: PathBuf,
    check: ClipCheck,
}

impl Video {
    fn selection<'a>(
        manual: Option<&'a Self>,
        developer: bool,
        diagnostic: Option<&'a Self>,
    ) -> Option<&'a Self> {
        manual.or(diagnostic.filter(|_| developer))
    }
}

enum ClipCheck {
    Checking(Option<FrameScanProgress>),
    Ready(Clip),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Connection {
    Private,
    Wifi,
    Ethernet,
}

#[derive(Clone, Copy)]
enum Picker {
    PublicKey,
    Video(usize),
    Base(Board),
    Destination,
}

pub struct Wizard {
    dashboard: dashboard::Panel,
    single_network: bool,
    save_install: bool,
    editing: Option<crate::installations::Installation>,
    retry_save: Option<Arc<provision::Batch>>,
    install_name: Entity<InputState>,
    developer: bool,
    diagnostic: Option<Video>,
    public_key: Option<PathBuf>,
    verbose: bool,
    persistent: bool,
    monitor: monitor::Monitor,
    step: Step,
    furthest: Step,
    players: Vec<PlayerDraft>,
    next_id: usize,
    connection: Connection,
    ssid: Entity<InputState>,
    password: Entity<InputState>,
    country: Entity<InputState>,
    hidden: bool,
    bases: BTreeMap<Board, Source>,
    local_images: bool,
    software_version: Option<String>,
    software_notice: Option<String>,
    destination: Option<PathBuf>,
    scroll: ScrollHandle,
    dialog_open: bool,
    show_validation: bool,
    progress: Option<String>,
    error: Option<String>,
    result: Option<ExportResult>,
    output: Output,
    batch: Option<Arc<provision::Batch>>,
    active: usize,
    targets: Option<Vec<Card>>,
    writing: Option<String>,
    percent: Option<u8>,
    confirmed_writes: BTreeSet<usize>,
}

impl Wizard {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut wizard = Self {
            dashboard: dashboard::Panel::new(window, cx),
            single_network: false,
            save_install: true,
            editing: None,
            retry_save: None,
            install_name: Self::input(window, cx, |i| {
                i.placeholder("Installation name, e.g. North Gallery")
                    .validate(|s, _| s.chars().count() <= 80)
            }),
            developer: false,
            diagnostic: None,
            public_key: None,
            verbose: true,
            persistent: false,
            monitor: monitor::Monitor::new(window, cx),
            step: Step::Players,
            furthest: Step::Players,
            players: Vec::new(),
            next_id: 0,
            connection: Connection::Private,
            ssid: Self::input(window, cx, |input| input.placeholder("Wi-Fi SSID")),
            password: Self::password_input(window, cx),
            country: Self::input(window, cx, |input| {
                input
                    .placeholder("e.g. AU")
                    .validate(|text, _| text.chars().count() <= 2)
            }),
            hidden: false,
            bases: BTreeMap::new(),
            local_images: !downloads::configured(),
            software_version: None,
            software_notice: None,
            destination: None,
            scroll: ScrollHandle::new(),
            dialog_open: false,
            show_validation: false,
            progress: None,
            error: None,
            result: None,
            output: Output::Cards,
            batch: None,
            active: 0,
            targets: None,
            writing: None,
            percent: None,
            confirmed_writes: BTreeSet::new(),
        };
        wizard.add_player(window, cx);
        wizard.add_player(window, cx);
        wizard.dashboard.reload_updates();
        wizard
    }

    fn input(
        window: &mut Window,
        cx: &mut Context<Self>,
        configure: impl FnOnce(InputState) -> InputState,
    ) -> Entity<InputState> {
        let input = cx.new(|cx| configure(InputState::new(window, cx)));
        cx.subscribe_in(&input, window, |wizard, _, event, window, cx| match event {
            InputEvent::Change => {
                if wizard.step == Step::Network {
                    wizard.error = None;
                }
                cx.notify();
            }
            InputEvent::PressEnter { secondary: false } => wizard.submit(window, cx),
            _ => {}
        })
        .detach();
        input
    }

    fn password_input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        Self::input(window, cx, |input| input.masked(true))
    }

    pub fn busy(&self) -> bool {
        self.dialog_open || self.progress.is_some() || self.dashboard.updating
    }

    fn add_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = default_player_name(self.players.len());
        self.players.push(PlayerDraft {
            id: self.next_id,
            name: Self::input(window, cx, |input| {
                input
                    .default_value(name)
                    .validate(|text, _| text.chars().count() <= 50)
            }),
            board: Board::Zero2w,
            video: None,
        });
        self.next_id += 1;
        cx.notify();
    }

    fn remove_player(&mut self, cx: &mut Context<Self>) {
        if self.players.len() > 1 {
            self.players.pop();
            if !self.offline() && self.players.len() == 1 && self.connection == Connection::Private
            {
                self.connection = Connection::Wifi;
            }
            cx.notify();
        }
    }

    fn offline(&self) -> bool {
        self.players.len() == 1 && !self.developer && !self.single_network
    }

    fn steps(&self) -> &'static [Step] {
        match (self.offline(), self.output) {
            (true, Output::Cards) => &[Step::Players, Step::Files, Step::Review, Step::Write],
            (false, Output::Cards) => &[
                Step::Players,
                Step::Network,
                Step::Files,
                Step::Review,
                Step::Write,
            ],
            (true, Output::Files) => &[Step::Players, Step::Files, Step::Review],
            (false, Output::Files) => &[Step::Players, Step::Network, Step::Files, Step::Review],
        }
    }

    fn wifi(&self, cx: &App) -> Wifi {
        Wifi {
            country: self.country.read(cx).value().to_string(),
            ssid: self.ssid.read(cx).value().to_string(),
            password: self.password.read(cx).value().to_string(),
            hidden: self.hidden,
        }
    }

    fn boards(&self) -> impl Iterator<Item = Board> + '_ {
        Board::ALL
            .into_iter()
            .filter(|board| self.players.iter().any(|player| player.board == *board))
    }

    fn set_developer(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.developer = enabled;
        if enabled {
            if self.players.len() == 1 && self.connection == Connection::Private {
                self.connection = Connection::Wifi;
            }
            // Share one inspection across current and future rows. A manual
            // selection always wins, even if the scan finishes afterwards.
            if self
                .diagnostic
                .as_ref()
                .is_none_or(|v| matches!(v.check, ClipCheck::Failed(_)))
            {
                let path = diagnostic_path(&std::env::current_exe().unwrap_or_default());
                self.check_video(VideoTarget::Diagnostic, path, cx);
            }
        }
        cx.notify();
    }

    fn selected_video<'a>(&'a self, player: &'a PlayerDraft) -> Option<&'a Video> {
        Video::selection(
            player.video.as_ref(),
            self.developer,
            self.diagnostic.as_ref(),
        )
    }

    fn checking(&self) -> bool {
        self.players.iter().any(|player| {
            self.selected_video(player)
                .is_some_and(|video| matches!(video.check, ClipCheck::Checking(_)))
        })
    }

    fn validation(&self, step: Step, cx: &App) -> Option<String> {
        match step {
            Step::Players => {
                if self.developer && self.public_key.is_none() {
                    return Some("Choose your SSH public key for Developer Mode.".into());
                }
                let mut names = BTreeSet::new();
                for player in &self.players {
                    let name = player.name.read(cx).value();
                    if !provision::valid_name(&name) {
                        return Some("Use 1–50 lowercase letters, digits or internal hyphens for each player name.".into());
                    }
                    if !names.insert(name) {
                        return Some("Give each player a unique name.".into());
                    }
                }
                if self.checking() {
                    return Some("Wait for video checks to finish.".into());
                }
                let mut frames = None;
                let mut rate = None;
                for player in &self.players {
                    let Some(Video {
                        check: ClipCheck::Ready(clip),
                        ..
                    }) = self.selected_video(player)
                    else {
                        return Some("Choose a compatible video for each player.".into());
                    };
                    if *rate.get_or_insert(clip.fps) != clip.fps {
                        return Some(
                            "Frame rates differ. Choose videos with the same frame rate.".into(),
                        );
                    }
                    if *frames.get_or_insert(clip.frames) != clip.frames {
                        return Some(
                            "Frame counts differ. Choose videos with the same number of frames."
                                .into(),
                        );
                    }
                }
                None
            }
            Step::Network if self.connection == Connection::Private => {
                if self.players.len() == 1 {
                    return Some("Choose existing Wi-Fi or Ethernet for one player.".into());
                }
                provision::validate_country(&self.country.read(cx).value())
                    .err()
                    .map(|error| error.to_string())
            }
            Step::Network if self.connection == Connection::Wifi => self
                .wifi(cx)
                .validate()
                .err()
                .map(|error| error.to_string()),
            Step::Files => self
                .boards()
                .find(|board| !self.bases.contains_key(board))
                .map(|board| {
                    if self.local_images {
                        format!("Choose the {} base image.", board.label())
                    } else {
                        "Finish downloading player software first.".to_string()
                    }
                })
                .or_else(|| {
                    (self.output == Output::Files && self.destination.is_none())
                        .then(|| "Choose an export folder.".into())
                }),
            _ => None,
        }
    }

    fn navigate(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.step == step || step == Step::Write {
            return;
        }
        if self.step == Step::Write && !self.confirmed_writes.is_empty() && self.players.len() > 1 {
            let dialog=rfd::AsyncMessageDialog::new().set_parent(window)
                .set_title("Leave this set of cards?")
                .set_description("Leaving discards this batch’s verification progress. Finish all cards to save setup changes.")
                .set_buttons(rfd::MessageButtons::OkCancelCustom("Stay".into(),"Leave set".into()));
            self.dialog_open = true;
            cx.notify();
            cx.spawn_in(window, async move |wizard, cx| {
                let leave =
                    dialog.show().await == rfd::MessageDialogResult::Custom("Leave set".into());
                let _ = cx.update(|window, cx| {
                    let _ = wizard.update(cx, |wizard, cx| {
                        wizard.dialog_open = false;
                        if leave {
                            wizard.enter_step(step, window, cx);
                        }
                        cx.notify();
                    });
                });
            })
            .detach();
            return;
        }
        if self.step == Step::Network && step > self.step && self.connection == Connection::Wifi {
            if self.validation(Step::Network, cx).is_some() {
                self.show_validation = true;
                cx.notify();
            } else {
                self.offer_wifi_test(step, window, cx);
            }
            return;
        }
        self.enter_step(step, window, cx);
    }

    fn enter_step(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_resume();
        self.step = step;
        self.furthest = self.furthest.max(step);
        self.error = None;
        self.show_validation = false;
        self.retry_save = None;
        self.result = None;
        self.batch = None;
        self.active = 0;
        self.targets = None;
        self.confirmed_writes.clear();
        self.scroll.set_offset(point(px(0.), px(0.)));
        window.blur();
        if step == Step::Files && !self.local_images {
            self.load_software(cx);
        }
        cx.notify();
    }

    fn change_source(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.local_images = !self.local_images;
        self.bases.clear();
        self.software_version = None;
        self.software_notice = None;
        self.show_validation = false;
        self.error = None;
        if !self.local_images {
            self.load_software(cx);
        }
        cx.notify();
    }

    fn load_software(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.bases.clear();
        self.software_version = None;
        self.software_notice = None;
        self.error = None;
        self.progress = Some("Checking for player software…".into());
        let boards = self.boards().collect::<Vec<_>>();
        let (send, receive) = async_channel::unbounded();
        let task = cx.background_spawn(async move {
            downloads::prepare(&boards, move |status| {
                let _ = send.try_send(status);
            })
        });
        cx.spawn(async move |wizard, cx| {
            while let Ok(status) = receive.recv().await {
                let _ = wizard.update(cx, |wizard, cx| {
                    wizard.progress = Some(status);
                    cx.notify();
                });
            }
            let result = task.await;
            let _ = wizard.update(cx, |wizard, cx| {
                wizard.progress = None;
                match result {
                    Ok(selection) => {
                        wizard.bases = selection.sources;
                        wizard.software_version = Some(selection.version);
                        wizard.software_notice = selection.warning;
                    }
                    Err(error) => wizard.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn pick(&mut self, picker: Picker, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let dialog = rfd::AsyncFileDialog::new().set_parent(window);
        let dialog = match picker {
            Picker::PublicKey => dialog
                .set_title("Select an SSH public key")
                .add_filter("Public key", &["pub"])
                .set_directory(std::env::home_dir().unwrap_or_default().join(".ssh")),
            Picker::Video(id) => {
                let Some(player) = self.players.iter().find(|player| player.id == id) else {
                    return;
                };
                dialog
                    .set_title(format!(
                        "Choose a video for {}",
                        player.name.read(cx).value()
                    ))
                    .add_filter("MP4 video", &["mp4"])
            }
            Picker::Base(board) => dialog
                .set_title(format!("Select the {} base image", board.label()))
                .add_filter("SD card image", &["img"]),
            Picker::Destination => dialog.set_title("Select an export folder"),
        };
        self.dialog_open = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |wizard, cx| {
            let selected = match picker {
                Picker::Destination => dialog.pick_folder().await,
                _ => dialog.pick_file().await,
            };
            let _ = wizard.update(cx, |wizard, cx| {
                wizard.dialog_open = false;
                if let Some(selected) = selected {
                    let path = selected.path().to_owned();
                    match picker {
                        Picker::PublicKey => wizard.public_key = Some(path),
                        Picker::Video(id) => wizard.check_video(VideoTarget::Player(id), path, cx),
                        Picker::Base(board) => {
                            wizard.bases.insert(board, Source::Local(path));
                        }
                        Picker::Destination => wizard.destination = Some(path),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn check_video(&mut self, target: VideoTarget, path: PathBuf, cx: &mut Context<Self>) {
        let Some(slot) = self.video_slot(target) else {
            return;
        };
        *slot = Some(Video {
            path: path.clone(),
            check: ClipCheck::Checking(None),
        });
        let (send, receive) = async_channel::bounded(1);
        let check = cx.background_spawn(async move {
            provision::inspect_clip(&path, move |progress| {
                let _ = send.try_send(progress);
            })
        });
        cx.spawn(async move |wizard, cx| {
            while let Ok(progress) = receive.recv().await {
                let _ = wizard.update(cx, |wizard, cx| {
                    if let Some(video) = wizard.video_slot(target).and_then(Option::as_mut) {
                        video.check = ClipCheck::Checking(Some(progress));
                        cx.notify();
                    }
                });
            }
            let check = match check.await {
                Ok(clip) => ClipCheck::Ready(clip),
                Err(error) => ClipCheck::Failed(format!("{error:#}")),
            };
            let _ = wizard.update(cx, |wizard, cx| {
                // A player removed during inspection never shares its ID with a new row.
                if let Some(video) = wizard.video_slot(target).and_then(Option::as_mut) {
                    video.check = check;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn video_slot(&mut self, target: VideoTarget) -> Option<&mut Option<Video>> {
        match target {
            VideoTarget::Diagnostic => Some(&mut self.diagnostic),
            VideoTarget::Player(id) => self
                .players
                .iter_mut()
                .find(|player| player.id == id)
                .map(|player| &mut player.video),
        }
    }

    fn card_failure(&mut self, error: anyhow::Error, window: &mut Window, cx: &mut Context<Self>) {
        self.error = Some(format!("{error:#}"));
        if !error.is::<flash::DiskAccessDenied>() {
            return;
        }
        let status = match self.save_resume(cx) {
            Ok(()) => {
                "Your setup is saved. Reopen the installer to continue and confirm the card again."
                    .to_string()
            }
            Err(e) => {
                format!("Could not save setup for restart ({e:#}). Quitting will lose this setup.")
            }
        };
        let choice = window.prompt(
            gpui::PromptLevel::Warning,
            "macOS denied access to the disk",
            Some(&format!(
                "{status}\n\n{}",
                concat!(
                    "Administrator approval and Full Disk Access are separate. ",
                    "In Privacy & Security → Full Disk Access, enable interlupe. ",
                    "If it’s missing, use + to add the app shown in Finder. ",
                    "This grants broad access to files on your Mac.\n\n",
                    "You can also save image files without this permission."
                )
            )),
            &["Cancel", "Open Settings"],
            cx,
        );
        self.dialog_open = true;
        cx.spawn(async move |wizard, cx| {
            let open = choice.await.ok() == Some(1);
            let _ = wizard.update(cx, |wizard, cx| {
                wizard.dialog_open = false;
                if open {
                    if let Ok(exe) = std::env::current_exe()
                        && let Some(bundle) = exe
                            .ancestors()
                            .find(|p| p.extension().is_some_and(|ext| ext == "app"))
                    {
                        cx.reveal_path(bundle);
                    }
                    cx.open_url(
                        "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn scan_cards(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.active = index;
        self.targets = None;
        self.error = None;
        self.progress = Some("Looking for removable cards…".into());
        cx.notify();
        let scan = cx.background_spawn(async { flash::cards() });
        cx.spawn_in(window, async move |wizard, cx| {
            let result = scan.await;
            let _ = cx.update(|window, cx| {
                let _ = wizard.update(cx, |wizard, cx| {
                    wizard.progress = None;
                    match result {
                        Ok(cards) => wizard.targets = Some(cards),
                        Err(error) => wizard.card_failure(error, window, cx),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn confirm_card(
        &mut self,
        index: usize,
        card: Card,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let Some(batch) = self.batch.clone() else {
            return;
        };
        let image = &batch.images[index];
        let dialog = rfd::AsyncMessageDialog::new().set_parent(window)
            .set_level(rfd::MessageLevel::Warning)
            .set_title("Erase this entire disk?")
            .set_description(format!("All partitions and data on {} will be lost.\n\nWrite the image for {} ({})? Check the disk identifier and capacity before continuing.",
                card.label(),image.name,image.board.label()))
            .set_buttons(rfd::MessageButtons::OkCancelCustom("Cancel".into(),"Erase and write".into()));
        self.dialog_open = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |wizard, cx| {
            let approved =
                dialog.show().await == rfd::MessageDialogResult::Custom("Erase and write".into());
            if wizard
                .update(cx, |wizard, cx| {
                    wizard.dialog_open = false;
                    if approved {
                        wizard.targets = None;
                        wizard.writing = Some(card.label());
                        wizard.scroll.set_offset(point(px(0.), px(0.)));
                        wizard.progress = Some("Preparing card…".into());
                    }
                    cx.notify();
                })
                .is_err()
                || !approved
            {
                return;
            }
            let (send, receive) = async_channel::unbounded();
            let source = batch.clone();
            let job = cx.background_spawn(async move {
                flash::write_card(&source, index, &card, move |message| {
                    let _ = send.try_send(message);
                })
            });
            while let Ok((message, percent)) = receive.recv().await {
                let _ = wizard.update(cx, |wizard, cx| {
                    wizard.progress = Some(message);
                    wizard.percent = percent;
                    cx.notify();
                });
            }
            let result = job.await;
            let _ = cx.update(|window, cx| {
                let _ = wizard.update(cx, |wizard, cx| {
                    wizard.progress = None;
                    let target = wizard.writing.take().unwrap_or_else(|| "SD card".into());
                    wizard.percent = None;
                    match result {
                        Ok(()) => {
                            wizard.clear_resume();
                            if record_write(&mut wizard.confirmed_writes, index, batch.images.len())
                            {
                                wizard.finish_dashboard(batch, cx);
                            }
                        }
                        Err(error) => wizard.card_failure(error.context(target), window, cx),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }

    fn finish_dashboard(&mut self, batch: Arc<provision::Batch>, cx: &mut Context<Self>) {
        if batch.installation().is_none() {
            return;
        }
        self.error = None;
        self.progress = Some("Saving installation and previews…".into());
        cx.spawn(async move |wizard, cx| {
            let source = batch.clone();
            let result = cx
                .background_spawn(async move { source.save_dashboard() })
                .await;
            let _ = wizard.update(cx, |wizard, cx| {
                wizard.progress = None;
                match result {
                    Ok(()) => {
                        wizard.editing = batch.installation().cloned();
                        wizard.retry_save = None;
                    }
                    Err(e) => {
                        wizard.error = Some(format!(
                            "Output complete, but Dashboard couldn’t save this setup. {e:#}"
                        ));
                        wizard.retry_save = Some(batch);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dashboard.open || self.busy() || self.result.is_some() || self.batch.is_some() {
            return;
        }
        if self.step != Step::Review {
            if self.validation(self.step, cx).is_some() {
                self.show_validation = true;
                cx.notify();
            } else if let Some(next) = self.steps().iter().copied().find(|step| *step > self.step) {
                self.navigate(next, window, cx);
            }
            return;
        }
        if let Some(step) = self
            .steps()
            .iter()
            .copied()
            .find(|step| self.validation(*step, cx).is_some())
        {
            self.navigate(step, window, cx);
            self.show_validation = true;
            return;
        }

        let request = ExportRequest {
            dashboard: (self.save_install && !self.offline()).then(|| {
                provision::DashboardRequest {
                    name: self.install_name.read(cx).value().to_string(),
                    previous: self.editing.clone(),
                }
            }),
            base_images: self.bases.clone(),
            players: self
                .players
                .iter()
                .map(|draft| {
                    let Some(Video {
                        check: ClipCheck::Ready(clip),
                        ..
                    }) = self.selected_video(draft)
                    else {
                        unreachable!("validated player video");
                    };
                    Player {
                        name: draft.name.read(cx).value().to_string(),
                        board: draft.board,
                        video: clip.clone(),
                    }
                })
                .collect(),
            developer: self.developer.then(|| provision::Developer {
                key: self.public_key.clone().expect("validated public key"),
                verbose: self.verbose,
                persistent: self.persistent,
            }),
            network: if self.offline() {
                Network::Offline
            } else {
                match self.connection {
                    Connection::Private => Network::Private {
                        country: self.country.read(cx).value().to_string(),
                    },
                    Connection::Wifi => Network::Wifi(self.wifi(cx)),
                    Connection::Ethernet => Network::Ethernet,
                }
            },
        };
        self.error = None;
        let destination = match self.output {
            Output::Cards => None,
            Output::Files => Some(self.destination.clone().expect("validated folder")),
        };
        self.progress = Some("Checking setup…".into());
        cx.notify();
        let (send, receive) = async_channel::unbounded();
        let export = cx.background_spawn(async move {
            let report = move |message| {
                let _ = send.try_send(message);
            };
            match destination {
                Some(folder) => provision::export(request, &folder, report)
                    .map(|(result, batch)| Prepared::Files(result, Arc::new(batch))),
                None => provision::prepare(request, &report)
                    .map(|(batch, _)| Prepared::Cards(Arc::new(batch))),
            }
        });
        cx.spawn_in(window, async move |wizard, cx| {
            while let Ok(message) = receive.recv().await {
                let _ = wizard.update(cx, |wizard, cx| {
                    wizard.progress = Some(message);
                    cx.notify();
                });
            }
            let result = export.await;
            let _ = cx.update(|window, cx| {
                let _ = wizard.update(cx, |wizard, cx| {
                    wizard.progress = None;
                    match result {
                        Ok(Prepared::Cards(batch)) => {
                            wizard.step = Step::Write;
                            wizard.batch = Some(batch);
                            wizard.scroll.set_offset(point(px(0.), px(0.)));
                            wizard.scan_cards(0, window, cx);
                        }
                        Ok(Prepared::Files(result, batch)) => {
                            wizard.finish_dashboard(batch, cx);
                            wizard.password = Self::password_input(window, cx);
                            wizard.result = Some(result);
                            wizard.scroll.set_offset(point(px(0.), px(0.)));
                        }
                        Err(error) => wizard.error = Some(format!("{error:#}")),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
}

fn record_write(written: &mut BTreeSet<usize>, index: usize, total: usize) -> bool {
    index < total && written.insert(index) && written.len() == total
}

#[test]
fn save_only_on_first_complete_set() {
    let mut written = BTreeSet::new();
    for i in [2, 0, 0, 2] {
        assert!(!record_write(&mut written, i, 3));
    }
    assert!(record_write(&mut written, 1, 3));
    assert!(!record_write(&mut written, 1, 3));
    written.clear();
    assert!(record_write(&mut written, 0, 1));
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod diagnostic_tests {
    use super::*;

    #[test]
    fn defaults_only_fill_empty_rows_in_developer_mode() {
        let diagnostic = Video {
            path: DIAGNOSTIC.into(),
            check: ClipCheck::Checking(None),
        };
        let manual = Video {
            path: "art.mp4".into(),
            check: ClipCheck::Checking(None),
        };
        assert!(Video::selection(None, false, Some(&diagnostic)).is_none());
        assert!(Video::selection(None, true, None).is_none());
        assert_eq!(
            Video::selection(None, true, Some(&diagnostic))
                .unwrap()
                .path,
            diagnostic.path
        );
        for enabled in [true, false] {
            assert_eq!(
                Video::selection(Some(&manual), enabled, Some(&diagnostic))
                    .unwrap()
                    .path,
                manual.path
            );
        }
    }

    #[test]
    fn diagnostic_is_available_in_sources_and_resolves_inside_the_bundle() {
        assert!(diagnostic_path(Path::new("target/release/installer")).is_file());
        let app = Path::new("/Applications/interlupe.app/Contents");
        assert_eq!(
            diagnostic_path(&app.join("MacOS/video-sync-installer")),
            app.join("Resources").join(DIAGNOSTIC)
        );
    }

    #[test]
    #[ignore = "requires ffprobe"]
    fn diagnostic_passes_installation_validation() {
        let path = diagnostic_path(&std::env::current_exe().unwrap());
        let clip = provision::inspect_clip(&path, |_| {}).unwrap();
        let stream = video_sync::media::read_stream(
            &path,
            video_sync::clock::monotonic() + 30.0,
            clip.frames,
        )
        .unwrap();
        assert_eq!(stream.audio, Some(video_sync::media::Audio::Aac));
        assert_eq!(
            (clip.width, clip.height, clip.frames, clip.fps),
            (1920, 1080, 3600, video_sync::rate::FrameRate::THIRTY)
        );
    }
}
