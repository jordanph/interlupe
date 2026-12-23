mod monitor;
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

const MAX_PLAYERS: usize = 16;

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
    Files(ExportResult),
}

struct PlayerDraft {
    id: usize,
    name: Entity<InputState>,
    board: Board,
    video: Option<Video>,
}

struct Video {
    path: PathBuf,
    check: ClipCheck,
}

enum ClipCheck {
    Checking(Option<FrameScanProgress>),
    Ready(Clip),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
    developer: bool,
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
            developer: false,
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
        self.dialog_open || self.progress.is_some()
    }

    fn add_player(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.players.len() == MAX_PLAYERS {
            return;
        }
        let name = format!("video-{}", (b'a' + self.players.len() as u8) as char);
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
            if self.developer && self.players.len() == 1 && self.connection == Connection::Private {
                self.connection = Connection::Wifi;
            }
            cx.notify();
        }
    }

    fn offline(&self) -> bool {
        self.players.len() == 1 && !self.developer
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

    fn checking(&self) -> bool {
        self.players.iter().any(|player| {
            player
                .video
                .as_ref()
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
                    }) = &player.video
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
                .set_description("Going back creates a new set of player addresses. To keep the cards in sync, finish this set now or rewrite all players together later.")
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
        self.step = step;
        self.furthest = self.furthest.max(step);
        self.error = None;
        self.show_validation = false;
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
                        Picker::Video(id) => wizard.check_video(id, path, cx),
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

    fn check_video(&mut self, id: usize, path: PathBuf, cx: &mut Context<Self>) {
        let Some(player) = self.players.iter_mut().find(|player| player.id == id) else {
            return;
        };
        player.video = Some(Video {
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
                    if let Some(video) = wizard.player_video_mut(id) {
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
                if let Some(video) = wizard.player_video_mut(id) {
                    video.check = check;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn player_video_mut(&mut self, id: usize) -> Option<&mut Video> {
        self.players
            .iter_mut()
            .find(|player| player.id == id)?
            .video
            .as_mut()
    }

    fn scan_cards(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.active = index;
        self.targets = None;
        self.error = None;
        self.progress = Some("Looking for removable cards…".into());
        cx.notify();
        let scan = cx.background_spawn(async { flash::cards() });
        cx.spawn(async move |wizard, cx| {
            let result = scan.await;
            let _ = wizard.update(cx, |wizard, cx| {
                wizard.progress = None;
                match result {
                    Ok(cards) => wizard.targets = Some(cards),
                    Err(error) => wizard.error = Some(format!("{error:#}")),
                }
                cx.notify();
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
        cx.spawn(async move |wizard, cx| {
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
            let job = cx.background_spawn(async move {
                flash::write_card(&batch, index, &card, move |message| {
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
            let _ = wizard.update(cx, |wizard, cx| {
                wizard.progress = None;
                wizard.writing = None;
                wizard.percent = None;
                match result {
                    Ok(()) => {
                        wizard.confirmed_writes.insert(index);
                    }
                    Err(error) => wizard.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.result.is_some() || self.batch.is_some() {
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
            base_images: self.bases.clone(),
            players: self
                .players
                .iter()
                .map(|draft| {
                    let Some(Video {
                        check: ClipCheck::Ready(clip),
                        ..
                    }) = &draft.video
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
                Some(folder) => provision::export(request, &folder, report).map(Prepared::Files),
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
                            wizard.scan_cards(0, cx);
                        }
                        Ok(Prepared::Files(result)) => {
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

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
