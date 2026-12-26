use gpui::{App, Context, Div, FontWeight, Render, Rgba, Window, div, prelude::*, rgb};
use gpui_component::{
    ActiveTheme, Disableable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputState},
    progress::Progress,
};

use super::*;

impl Step {
    fn label(self) -> &'static str {
        match self {
            Self::Players => "Players",
            Self::Network => "Network",
            Self::Files => "Output",
            Self::Write => "Write SD cards",
            Self::Review => "Review",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Players => "Players and videos",
            Self::Network => "Network connection",
            Self::Files => "Output and player software",
            Self::Write => "Write SD cards",
            Self::Review => "Review setup",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Players => "Name each Raspberry Pi Zero 2 W and choose its H.264 MP4.",
            Self::Network => "Choose how the players will connect to the same local network.",
            Self::Files => "Choose how to prepare your SD cards.",
            Self::Review => "Check the player assignments and output settings.",
            Self::Write => "Choose a player and insert a separate card for each one.",
        }
    }
}

pub(super) fn column() -> Div {
    div().flex().flex_col()
}

pub(super) fn row() -> Div {
    div().flex().items_center().gap_3()
}

pub(super) fn muted(cx: &App) -> Div {
    div().text_sm().text_color(cx.theme().muted_foreground)
}

fn error_color(cx: &App) -> Rgba {
    if cx.theme().is_dark() {
        rgb(0xff9d9d)
    } else {
        rgb(0x9c2020)
    }
}

pub(super) fn label(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

pub(super) fn card(cx: &App) -> Div {
    column()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
}

fn field(text: &'static str, state: &Entity<InputState>) -> Div {
    column()
        .gap_2()
        .child(label(text))
        .child(Input::new(state).w_full())
}

fn clip_details(clip: &Clip) -> String {
    format!(
        "{} × {} · {} fps · {} frames",
        clip.width, clip.height, clip.fps, clip.frames
    )
}

impl Wizard {
    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let limit = if self.result.is_some() {
            self.furthest
        } else {
            self.steps()
                .iter()
                .copied()
                .find(|step| self.validation(*step, cx).is_some())
                .unwrap_or(Step::Review)
                .min(self.furthest)
        };
        column()
            .w(px(158.))
            .flex_shrink_0()
            .gap_5()
            .px_3()
            .py_6()
            .border_r_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted)
            .child(
                column().px_2().child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .child("Video Sync Installer"),
                ),
            )
            .child(
                column()
                    .gap_1()
                    .children(self.steps().iter().copied().map(|step| {
                        Button::new(("setup-step", step as usize))
                            .label(step.label())
                            .w_full()
                            .when(step == self.step && !self.dashboard.open, |button| {
                                button.primary()
                            })
                            .when(step != self.step || self.dashboard.open, |button| {
                                button.ghost()
                            })
                            .disabled(self.busy() || (step != self.step && step > limit))
                            .on_click(cx.listener(move |wizard, _, window, cx| {
                                wizard.close_dashboard(window, cx);
                                wizard.navigate(step, window, cx);
                            }))
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("dashboard")
                    .label("Dashboard")
                    .w_full()
                    .map(|b| {
                        if self.dashboard.open {
                            b.primary()
                        } else {
                            b.outline()
                        }
                    })
                    .disabled(self.busy())
                    .on_click(cx.listener(|w, _, window, cx| w.show_dashboard(window, cx))),
            )
    }
    pub(super) fn legacy_button(&self, cx: &Context<Self>) -> Div {
        div().child(
            Button::new("monitor")
                .outline()
                .label("Live monitor")
                .disabled(self.busy())
                .on_click(cx.listener(|wizard, _, window, cx| wizard.open_monitor(window, cx))),
        )
    }

    fn players_view(&self, cx: &Context<Self>) -> Div {
        let count = self.players.len();
        let frames = self
            .players
            .iter()
            .filter_map(|player| match self.selected_video(player) {
                Some(Video {
                    check: ClipCheck::Ready(clip),
                    ..
                }) => Some((clip.frames, clip.fps)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let matched = frames
            .first()
            .filter(|first| frames.len() == count && frames.iter().all(|frames| frames == *first));

        column()
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .child(label(format!(
                        "{count} {}",
                        if count == 1 { "player" } else { "players" }
                    )))
                    .child(div().flex_1())
                    .child(
                        Button::new("remove-player")
                            .outline()
                            .label("Remove last")
                            .disabled(self.busy() || count == 1)
                            .on_click(cx.listener(|wizard, _, _, cx| wizard.remove_player(cx))),
                    )
                    .child(
                        Button::new("add-player")
                            .outline()
                            .label("Add player")
                            .disabled(self.busy() || count == MAX_PLAYERS)
                            .on_click(
                                cx.listener(|wizard, _, window, cx| wizard.add_player(window, cx)),
                            ),
                    ),
            )
            .child(card(cx)
                .when(count==1 && !self.developer,|v|v.child(Checkbox::new("single-network")
                    .label("Connect this player to Wi-Fi or Ethernet for Dashboard")
                    .checked(self.single_network)
                    .on_click(cx.listener(|w,on,_,cx|{
                        w.single_network = *on;
                        if *on {
                            w.save_install=true;
                            if w.connection==Connection::Private{w.connection=Connection::Wifi;}
                        }
                        cx.notify();
                    }))))
                .child(Checkbox::new("developer").label("Developer Mode").checked(self.developer)
                    .on_click(cx.listener(|wizard, enabled, _, cx| {
                        wizard.set_developer(*enabled, cx);
                    })))
                .when(self.developer, |view| view
                    .child(muted(cx).child("Empty players use the two-minute Big Buck Bunny test clip with stereo audio. Enables SSH, test deployments and reboot access for the selected key on every card. Use a trusted network."))
                    .child(self.file_row("public-key","SSH public key".into(),self.public_key.as_deref(), Picker::PublicKey,cx))
                    .child(Checkbox::new("verbose").label("Log health every second and record frame gaps").checked(self.verbose)
                        .on_click(cx.listener(|wizard, enabled, _, cx| {wizard.verbose = *enabled; cx.notify();})))
                    .child(Checkbox::new("persistent").label("Keep up to 8 MiB of player logs on each SD card").checked(self.persistent)
                        .on_click(cx.listener(|wizard, enabled, _, cx| {wizard.persistent = *enabled; cx.notify();})))
                    .when(self.persistent,|view| view.child(muted(cx).child("Extra writes can affect playback timing and SD card wear.")))))
            .when_some(matched, |view, (frames, fps)| {
                view.child(muted(cx).child(if count == 1 {
                    format!("{frames} frames at {fps} fps")
                } else {
                    format!("{frames} matching frames at {fps} fps")
                }))
            })
            .children(
                self.players
                    .iter()
                    .enumerate()
                    .map(|(index, player)| self.player_card(index, player, cx)),
            )
    }

    fn player_card(
        &self,
        index: usize,
        player: &PlayerDraft,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let id = player.id;
        let (video, details) = match self.selected_video(player) {
            Some(Video { path, check }) => {
                let details = match check {
                    ClipCheck::Checking(progress) => video_progress(*progress, cx),
                    ClipCheck::Ready(clip) => muted(cx).child(clip_details(clip)),
                    ClipCheck::Failed(error) => {
                        muted(cx).text_color(error_color(cx)).child(error.clone())
                    }
                };
                (filename(path), Some(details))
            }
            None => (
                self.editing
                    .as_ref()
                    .and_then(|item| item.players.get(index))
                    .map_or_else(
                        || "No video selected".into(),
                        |p| format!("Choose {} or a replacement", p.video),
                    ),
                None,
            ),
        };
        div().id(("player", id)).child(
            card(cx)
                .child(label(format!("Player {}", index + 1)))
                .child(field("Name", &player.name))
                .child(
                    row()
                        .child(muted(cx).flex_1().min_w_0().truncate().child(video))
                        .child(
                            Button::new("video")
                                .outline()
                                .label("Choose video…")
                                .disabled(
                                    self.busy()
                                        || player.video.as_ref().is_some_and(|video| {
                                            matches!(video.check, ClipCheck::Checking(_))
                                        }),
                                )
                                .on_click(cx.listener(move |wizard, _, window, cx| {
                                    wizard.pick(Picker::Video(id), window, cx);
                                })),
                        ),
                )
                .children(details),
        )
    }

    fn network_view(&self, cx: &Context<Self>) -> Div {
        if self.progress.is_some() {
            return card(cx)
                .child(label(format!(
                    "Trying to join “{}”…",
                    self.ssid.read(cx).value()
                )))
                .child(muted(cx).child("Your Mac may briefly lose its Wi-Fi connection."));
        }
        card(cx)
            .child(label("Connection type"))
            .child(row().children([
                (Connection::Private, "Private Wi-Fi"),
                (Connection::Wifi, "Existing Wi-Fi"),
                (Connection::Ethernet, "Ethernet"),
            ].map(|(connection, name)| {
                Button::new(name).label(name).disabled(connection == Connection::Private && self.players.len() == 1)
                    .map(|button| if self.connection == connection { button.primary() } else { button.outline() })
                    .on_click(cx.listener(move |wizard, _, _, cx| {
                        wizard.connection = connection;
                        wizard.error = None;
                        cx.notify();
                    }))
            })))
            .map(|view| match self.connection {
                Connection::Private => view
                    .child(muted(cx).child("No router required. One player hosts a private 2.4 GHz network. The others join automatically. Enter the country code where the players will run."))
                    .child(field("Country", &self.country).w(px(100.))),
                Connection::Wifi => view
                    .child(muted(cx).child("Use the same 2.4 GHz WPA2 Personal network for every player."))
                    .child(row().flex_wrap()
                        .child(field("Network name", &self.ssid).flex_1().min_w(px(135.)))
                        .child(field("Password", &self.password).flex_1().min_w(px(125.)))
                        .child(field("Country", &self.country).w(px(80.))))
                    .child(Checkbox::new("hidden-network").label("Hidden network").checked(self.hidden)
                        .on_click(cx.listener(|wizard, hidden, _, cx| {
                            wizard.hidden = *hidden;
                            wizard.error = None;
                            cx.notify();
                        }))),
                Connection::Ethernet => view.child(muted(cx).child(
                    "Connect the players to the same router or switch. Current images can assign link-local addresses without DHCP. Zero 2 W players need a supported USB Ethernet adapter.",
                )),
            })
    }

    fn file_row(
        &self,
        id: &'static str,
        heading: String,
        path: Option<&Path>,
        picker: Picker,
        cx: &Context<Self>,
    ) -> Div {
        let (action, empty) = match picker {
            Picker::PublicKey => ("Choose key…", "Select a .pub file"),
            Picker::Destination => ("Choose folder…", "No folder selected"),
            _ => ("Choose image…", "No image selected"),
        };
        row()
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(label(heading))
                    .child(
                        muted(cx).truncate().child(
                            path.map(|path| path.display().to_string())
                                .unwrap_or_else(|| empty.into()),
                        ),
                    ),
            )
            .child(
                Button::new(id)
                    .outline()
                    .label(action)
                    .disabled(self.busy())
                    .on_click(
                        cx.listener(move |wizard, _, window, cx| wizard.pick(picker, window, cx)),
                    ),
            )
    }

    fn files_view(&self, cx: &Context<Self>) -> Div {
        let modes = row().flex_wrap().children(
            [
                (Output::Cards, "Write SD cards"),
                (Output::Files, "Save image files"),
            ]
            .map(|(output, title)| {
                Button::new(title)
                    .label(title)
                    .map(|button| {
                        if self.output == output {
                            button.primary()
                        } else {
                            button.outline()
                        }
                    })
                    .disabled(self.busy())
                    .on_click(cx.listener(move |wizard, _, _, cx| {
                        wizard.output = output;
                        wizard.show_validation = false;
                        wizard.error = None;
                        cx.notify();
                    }))
            }),
        );
        let output = card(cx).child(label("Output")).child(modes);
        let output = match self.output {
            Output::Cards => {
                output.child(muted(cx).child(
                    "Write one player at a time. Temporary files are removed after each card.",
                ))
            }
            Output::Files => output
                .child(muted(cx).child("Save an .img file for each player and a SHA256SUMS file."))
                .child(self.file_row(
                    "destination",
                    "Export folder".into(),
                    self.destination.as_deref(),
                    Picker::Destination,
                    cx,
                )),
        };
        let software = card(cx).child(label("Player software"));
        let software = if self.local_images {
            software.children(self.boards().map(|board| {
                self.file_row(
                    board.slug(),
                    format!("{} base image", board.label()),
                    self.bases.get(&board).map(Source::path),
                    Picker::Base(board),
                    cx,
                )
            }))
        } else {
            software
                .child(muted(cx).child("Required downloads are saved on this Mac for offline use."))
                .children(self.boards().map(|board| {
                    let status = match &self.software_version {
                        Some(version) => format!("Ready · {version}"),
                        None if self.busy() => "Preparing…".into(),
                        None => "Unavailable".into(),
                    };
                    row()
                        .justify_between()
                        .child(label(board.label()))
                        .child(muted(cx).child(status))
                }))
                .when_some(self.software_notice.clone(), |view, notice| {
                    view.child(muted(cx).child(notice))
                })
        };
        let controls = row()
            .flex_wrap()
            .when(!self.local_images, |view| {
                view.child(
                    Button::new("refresh-software")
                        .outline()
                        .label(if self.error.is_some() {
                            "Retry"
                        } else {
                            "Check for updates"
                        })
                        .disabled(self.busy())
                        .on_click(cx.listener(|wizard, _, _, cx| wizard.load_software(cx))),
                )
                .child(
                    Button::new("show-downloads")
                        .outline()
                        .label("Show downloads in Finder")
                        .disabled(self.busy())
                        .on_click(cx.listener(|_, _, _, cx| {
                            if let Ok(dir) = downloads::cache_dir() {
                                cx.reveal_path(&dir);
                            }
                        })),
                )
            })
            .when(downloads::configured(), |view| {
                view.child(
                    Button::new("image-source")
                        .outline()
                        .label(if self.local_images {
                            "Use automatic downloads"
                        } else {
                            "Advanced · Use local images"
                        })
                        .disabled(self.busy())
                        .on_click(cx.listener(|wizard, _, _, cx| wizard.change_source(cx))),
                )
            });
        column()
            .gap_4()
            .child(output)
            .child(software.child(controls))
    }

    fn write_view(&self, cx: &Context<Self>) -> Div {
        let batch = self.batch.as_ref().expect("prepared batch");
        let index = self.active;
        let image = &batch.images[index];
        let count = self.confirmed_writes.len();
        let total = batch.images.len();
        let heading = format!(
            "{}  ·  {}  ·  {:.1} MiB",
            image.name,
            image.board.label(),
            image.bytes as f64 / 1048576.
        );
        if let Some(target) = &self.writing {
            return card(cx)
                .gap_5()
                .child(label(heading))
                .child(muted(cx).child(target.clone()))
                .child(
                    row()
                        .child(
                            div()
                                .flex_1()
                                .text_xl()
                                .child(self.progress.clone().unwrap_or_default()),
                        )
                        .when_some(self.percent, |view, p| {
                            view.child(
                                div()
                                    .text_2xl()
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("{p}%")),
                            )
                        }),
                )
                .when_some(self.percent, |view, p| {
                    view.child(Progress::new().h(px(18.)).value(p as f32))
                })
                .child(
                    muted(cx)
                        .child("Leave the card connected until verification and ejection finish."),
                );
        }
        let done = self.confirmed_writes.contains(&index);
        let next = (0..total).find(|i| !self.confirmed_writes.contains(i));
        let players = batch.images.iter().enumerate().map(|(n, item)| {
            let title = if self.confirmed_writes.contains(&n) {
                format!("✓ {}", item.name)
            } else {
                item.name.clone()
            };
            Button::new(("player-card", n))
                .label(title)
                .map(|button| {
                    if index == n {
                        button.primary()
                    } else {
                        button.outline()
                    }
                })
                .disabled(self.busy())
                .on_click(
                    cx.listener(move |wizard, _, window, cx| wizard.scan_cards(n, window, cx)),
                )
        });
        let selection = card(cx)
            .child(
                row()
                    .child(label("Player").flex_1())
                    .child(muted(cx).child(format!("{count} of {total} verified"))),
            )
            .child(row().flex_wrap().children(players))
            .child(label(heading))
            .when_some(image.hostname.clone(), |view, name| {
                view.child(muted(cx).child(name))
            });

        let finished = done && self.targets.is_none() && !self.busy() && self.error.is_none();
        let mut body = column().gap_4().child(selection);
        if finished {
            let title = if next.is_none() {
                "All cards verified and ejected"
            } else {
                "Card verified and ejected"
            };
            let success = card(cx)
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(muted(cx).child(format!("Remove this card and label it {}.", image.name)))
                .when_some(next, |view, n| {
                    view.child(
                        Button::new("next-card")
                            .primary()
                            .label(format!("Choose card for {}", batch.images[n].name))
                            .on_click(cx.listener(move |wizard, _, window, cx| {
                                wizard.scan_cards(n, window, cx)
                            })),
                    )
                });
            body = body.child(success);
        }
        let refresh = Button::new("refresh")
            .outline()
            .label(if finished {
                "Write another copy"
            } else {
                "Refresh"
            })
            .disabled(self.busy())
            .on_click(
                cx.listener(move |wizard, _, window, cx| wizard.scan_cards(index, window, cx)),
            );
        let mut destination = card(cx).child(
            row()
                .child(
                    div()
                        .flex_1()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Destination SD card"),
                )
                .child(refresh),
        );
        if let Some(cards) = &self.targets {
            let notice = if cards.is_empty() {
                "No writable cards found. Insert an SD card and select Refresh."
            } else {
                "USB drives may also appear. Check the disk and capacity. Writing erases the entire disk."
            };
            destination = destination.child(muted(cx).child(notice));
            for (n, target) in cards.iter().enumerate() {
                let small = target.bytes < image.bytes;
                let target = target.clone();
                let details = format!(
                    "{:.2} GB  ·  /dev/{}",
                    target.bytes as f64 / 1e9,
                    target.disk
                );
                let button = Button::new(("erase", n))
                    .danger()
                    .label(if small {
                        "Too small"
                    } else {
                        "Erase and write…"
                    })
                    .disabled(self.busy() || small)
                    .on_click(cx.listener(move |wizard, _, window, cx| {
                        wizard.confirm_card(index, target.clone(), window, cx)
                    }));
                destination = destination.child(
                    row()
                        .flex_wrap()
                        .rounded_md()
                        .p_4()
                        .bg(cx.theme().muted)
                        .child(
                            column()
                                .flex_1()
                                .gap_1()
                                .child(label(cards[n].name.clone()))
                                .child(muted(cx).child(details)),
                        )
                        .child(button),
                );
            }
        }
        body.child(destination)
    }

    fn review_view(&self, cx: &Context<Self>) -> Div {
        if let Some(result) = &self.result {
            return card(cx)
                .child(label("Saved image files"))
                .child(muted(cx).child(result.directory.display().to_string()))
                .child(muted(cx).child(format!("{} frames at {} fps", result.frames, result.fps)))
                .children(result.images.iter().map(|image| {
                    column()
                        .child(label(format!("{} · {}", image.name, image.filename)))
                        .child(muted(cx).child(format!(
                            "{} · {:.1} MiB",
                            image.board.label(),
                            image.bytes as f64 / 1048576.
                        )))
                        .when_some(image.hostname.clone(), |view, name| {
                            view.child(muted(cx).child(name))
                        })
                }))
                .when(
                    !self.offline() && self.connection != Connection::Ethernet,
                    |view| {
                        view.child(
                            muted(cx).child(
                                "The images contain the Wi-Fi access key. Keep them private.",
                            ),
                        )
                    },
                );
        }
        let network = if self.offline() {
            "Offline playback".into()
        } else {
            match self.connection {
                Connection::Private => format!(
                    "Private Wi-Fi · {}",
                    self.country.read(cx).value().to_ascii_uppercase()
                ),
                Connection::Ethernet => "Ethernet · Automatic".into(),
                Connection::Wifi => format!(
                    "Wi-Fi · {} · {}{}",
                    self.ssid.read(cx).value(),
                    self.country.read(cx).value().to_ascii_uppercase(),
                    if self.hidden {
                        " · Hidden network"
                    } else {
                        ""
                    },
                ),
            }
        };
        column()
            .gap_3()
            .when(self.editing.is_some() && self.save_install && !self.offline(), |v| v.child(card(cx)
                .child(label("Update this installation"))
                .child(muted(cx).child("For a replacement, keep the same settings and select just that player on Write. Changes to players, network or timing require rewriting the whole set. Dashboard updates after all cards verify or images export."))))
            .when(self.editing.is_some() && (!self.save_install || self.offline()), |v| v.child(card(cx)
                .child(label("Separate setup"))
                .child(muted(cx).child("These cards will not join the saved installation. Keep networking and Save to Dashboard enabled to reflash a replacement."))))
            .when(!self.offline(),|v|v.child(card(cx).child(Checkbox::new("save-install").label("Save to Dashboard on this Mac").checked(self.save_install).on_click(cx.listener(|w,on,_,cx|{w.save_install = *on;cx.notify();})))
 .when(self.save_install,|v|v.child(field("Installation name",&self.install_name)).child(muted(cx).child("Leave blank for an automatic name. Enables local health and playback controls. Keep cards and exported images private.")))))
 .child(
                card(cx)
                    .child(label("Players"))
                    .when(self.developer, |view| {
                        view.child(label("Developer Mode · SSH enabled"))
                            .child(muted(cx).child(format!(
                                "{} · {} · {}",
                                self.public_key.as_ref().unwrap().display(),
                                if self.verbose {
                                    "Verbose"
                                } else {
                                    "Standard health"
                                },
                                if self.persistent {
                                    "SD + RAM"
                                } else {
                                    "RAM only"
                                }
                            )))
                    })
                    .children(self.players.iter().map(|player| {
                        column()
                            .child(label(format!(
                                "{} · {}",
                                player.name.read(cx).value(),
                                player.board.label()
                            )))
                            .when_some(self.selected_video(player), |view, video| {
                                let details = match &video.check {
                                    ClipCheck::Ready(clip) => format!(
                                        "{} · {}",
                                        filename(&video.path),
                                        clip_details(clip)
                                    ),
                                    _ => filename(&video.path),
                                };
                                view.child(muted(cx).child(details))
                            })
                    })),
            )
            .child(
                card(cx)
                    .child(label("Network"))
                    .child(muted(cx).child(network)),
            )
            .child(
                card(cx)
                    .child(label(if self.output == Output::Cards {
                        "Write SD cards"
                    } else {
                        "Save image files"
                    }))
                    .children(self.boards().filter_map(|board| {
                        self.bases.get(&board).map(|path| {
                            column().child(label(board.label())).child(muted(cx).child(
                                match &self.software_version {
                                    Some(version) => format!("Player software {version}"),
                                    None => path.path().display().to_string(),
                                },
                            ))
                        })
                    }))
                    .when_some(
                        self.destination
                            .as_deref()
                            .filter(|_| self.output == Output::Files),
                        |view, path| {
                            view.child(
                                column()
                                    .child(label("Export folder"))
                                    .child(muted(cx).child(path.display().to_string())),
                            )
                        },
                    ),
            )
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let validation = self
            .show_validation
            .then(|| self.validation(self.step, cx))
            .flatten();
        let error = self.error.as_ref().or(validation.as_ref());
        let previous = self
            .steps()
            .iter()
            .copied()
            .rev()
            .find(|step| *step < self.step);
        let action = match self.step {
            Step::Review if self.progress.is_some() => "Preparing…".into(),
            Step::Review if self.output == Output::Cards => "Continue to SD cards".into(),
            Step::Review if self.players.len() == 1 => "Create 1 image".into(),
            Step::Review => format!("Create {} images", self.players.len()),
            _ => "Continue".into(),
        };
        column()
            .flex_shrink_0()
            .gap_3()
            .px_6()
            .py_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .when_some(error, |view, error| {
                view.child(
                    div()
                        .id("validation")
                        .max_h(px(92.))
                        .overflow_y_scroll()
                        .rounded_md()
                        .p_2()
                        .bg(cx.theme().danger.opacity(0.08))
                        .text_color(error_color(cx))
                        .text_sm()
                        .child(error.clone()),
                )
            })
            .child(
                row()
                    .when_some(previous, |view, step| {
                        view.child(
                            Button::new("back")
                                .outline()
                                .label("Back")
                                .disabled(self.busy())
                                .on_click(cx.listener(move |wizard, _, window, cx| {
                                    wizard.navigate(step, window, cx)
                                })),
                        )
                    })
                    .child(
                        muted(cx)
                            .flex_1()
                            .min_w_0()
                            .children(self.progress.clone().filter(|_| self.writing.is_none())),
                    )
                    .when_some(self.retry_save.clone(), |v, batch| {
                        v.child(
                            Button::new("retry-save")
                                .primary()
                                .label("Retry Dashboard save")
                                .disabled(self.busy())
                                .on_click(cx.listener(move |w, _, _, cx| {
                                    w.finish_dashboard(batch.clone(), cx)
                                })),
                        )
                    })
                    .when(self.result.is_none() && self.step != Step::Write, |view| {
                        view.child(
                            Button::new("continue")
                                .primary()
                                .label(action)
                                .disabled(
                                    self.busy() || (self.step == Step::Players && self.checking()),
                                )
                                .on_click(
                                    cx.listener(|wizard, _, window, cx| wizard.submit(window, cx)),
                                ),
                        )
                    }),
            )
    }
}

fn video_progress(progress: Option<FrameScanProgress>, cx: &App) -> Div {
    match progress {
        Some(FrameScanProgress {
            frames_scanned,
            indexed_frames: Some(total),
        }) if frames_scanned <= total => column()
            .gap_1()
            .child(muted(cx).child(format!(
                "Checking video… {frames_scanned} of {total} frames"
            )))
            .child(Progress::new().value(100. * frames_scanned as f32 / total as f32)),
        Some(progress) if progress.frames_scanned != 0 => muted(cx).child(format!(
            "Checking video… {} frames scanned",
            progress.frames_scanned
        )),
        _ => muted(cx).child("Checking video…"),
    }
}

impl Render for Wizard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.monitor.open {
            return self.monitor_view(cx);
        }
        if self.dashboard.open {
            return div()
                .id("dashboard-layout")
                .size_full()
                .flex()
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .child(self.sidebar(cx))
                .child(
                    div()
                        .id("dashboard-scroll")
                        .min_w_0()
                        .flex_1()
                        .overflow_y_scroll()
                        .child(self.dashboard_view(cx)),
                );
        }
        let body = match self.step {
            Step::Players => self.players_view(cx),
            Step::Network => self.network_view(cx),
            Step::Files => self.files_view(cx),
            Step::Review => self.review_view(cx),
            Step::Write => self.write_view(cx),
        };
        div()
            .id("wizard")
            .tab_group()
            .size_full()
            .flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(self.sidebar(cx))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("step-content")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(
                                column()
                                    .w_full()
                                    .max_w(px(848.))
                                    .mx_auto()
                                    .gap_5()
                                    .px_6()
                                    .py_6()
                                    .child(
                                        column()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_2xl()
                                                    .font_weight(FontWeight::BOLD)
                                                    .child(if self.result.is_some() {
                                                        "Images ready"
                                                    } else {
                                                        self.step.title()
                                                    }),
                                            )
                                            .when(self.result.is_none(), |view| {
                                                view.child(muted(cx).child(self.step.description()))
                                            }),
                                    )
                                    .when_some(self.editing.as_ref(), |v, item| {
                                        v.child(
                                            row()
                                                .child(
                                                    label(format!("Setup · {}", item.name))
                                                        .flex_1(),
                                                )
                                                .child(
                                                    Button::new("new-setup")
                                                        .outline()
                                                        .label("New setup…")
                                                        .disabled(self.busy() || self.checking())
                                                        .on_click(cx.listener(
                                                            |w, _, window, cx| {
                                                                w.replace_setup(None, window, cx)
                                                            },
                                                        )),
                                                ),
                                        )
                                    })
                                    .child(body)
                                    .when_some(self.access(), |view, access| {
                                        view.child(self.access_view(access, cx))
                                    }),
                            ),
                    )
                    .child(self.footer(cx)),
            )
    }
}
