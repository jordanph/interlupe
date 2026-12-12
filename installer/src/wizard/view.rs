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
            Self::Files => "Image files",
            Self::Review => "Review",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Players => "Players and videos",
            Self::Network => "Network connection",
            Self::Files => "Image files",
            Self::Review => "Review setup",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Players => "Assign a Raspberry Pi model and an aligned H.264 MP4 to each player.",
            Self::Network => "Choose how the players will connect to the same local network.",
            Self::Files => {
                "Choose a Buildroot base for each Pi model and a folder for the exports."
            }
            Self::Review => "Check the configuration before creating one SD card image per player.",
        }
    }
}

impl Board {
    fn short_label(self) -> &'static str {
        match self {
            Self::Zero2w => "Zero 2 W",
            Self::Pi4 => "Pi 4 Model B",
        }
    }
}

fn column() -> Div {
    div().flex().flex_col()
}

fn row() -> Div {
    div().flex().items_center().gap_3()
}

fn muted(cx: &App) -> Div {
    div().text_sm().text_color(cx.theme().muted_foreground)
}

fn error_color(cx: &App) -> Rgba {
    if cx.theme().is_dark() {
        rgb(0xff9d9d)
    } else {
        rgb(0x9c2020)
    }
}

fn label(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn card(cx: &App) -> Div {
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
                            .when(step == self.step, |button| button.primary())
                            .when(step != self.step, |button| button.ghost())
                            .disabled(self.busy() || (step != self.step && step > limit))
                            .on_click(cx.listener(move |wizard, _, window, cx| {
                                wizard.navigate(step, window, cx);
                            }))
                    })),
            )
    }

    fn players_view(&self, cx: &Context<Self>) -> Div {
        let count = self.players.len();
        let frames = self
            .players
            .iter()
            .filter_map(|player| match &player.video {
                Some(Video {
                    check: ClipCheck::Ready(clip),
                    ..
                }) => Some(clip.frames),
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
            .when_some(matched, |view, frames| {
                view.child(muted(cx).child(if count == 1 {
                    format!("{frames} frames at 30 fps")
                } else {
                    format!("{frames} matching frames at 30 fps")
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
        let (video, details) = match &player.video {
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
            None => ("No video selected".into(), None),
        };
        div().id(("player", id)).child(
            card(cx)
                .child(label(format!("Player {}", index + 1)))
                .child(
                    row()
                        .items_end()
                        .flex_wrap()
                        .child(field("Name", &player.name).flex_1().min_w(px(134.)))
                        .child(column().gap_2().child(label("Pi model")).child(
                            div().flex().gap_1().children(Board::ALL.map(|board| {
                                Button::new(board.slug())
                                    .label(board.short_label())
                                    .map(|button| {
                                        if player.board == board {
                                            button.primary()
                                        } else {
                                            button.outline()
                                        }
                                    })
                                    .on_click(cx.listener(move |wizard, _, _, cx| {
                                        if let Some(player) =
                                            wizard.players.iter_mut().find(|player| player.id == id)
                                        {
                                            player.board = board;
                                            cx.notify();
                                        }
                                    }))
                            })),
                        )),
                )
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
                (Connection::Wifi, "Wi-Fi"),
                (Connection::Ethernet, "Ethernet"),
            ].map(|(connection, name)| {
                Button::new(name).label(name)
                    .map(|button| if self.connection == connection { button.primary() } else { button.outline() })
                    .on_click(cx.listener(move |wizard, _, _, cx| {
                        wizard.connection = connection;
                        wizard.error = None;
                        cx.notify();
                    }))
            })))
            .map(|view| match self.connection {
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
                    "Connect each Pi to the same local network with DHCP. Zero 2 W players need a supported USB Ethernet adapter.",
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
        card(cx)
            .children(self.boards().map(|board| {
                self.file_row(
                    board.slug(),
                    format!("{} base image", board.label()),
                    self.bases.get(&board).map(PathBuf::as_path),
                    Picker::Base(board),
                    cx,
                )
            }))
            .child(self.file_row(
                "destination",
                "Export folder".into(),
                self.destination.as_deref(),
                Picker::Destination,
                cx,
            ))
    }

    fn review_view(&self, cx: &Context<Self>) -> Div {
        if let Some(result) = &self.result {
            return card(cx)
                .child(label("Exported images"))
                .child(muted(cx).child(result.directory.display().to_string()))
                .child(muted(cx).child(format!("{} frames at {} fps", result.frames, result.fps)))
                .children(result.images.iter().enumerate().map(|(index,image)| {
                    let mut details = image.board.label().to_string();
                    if let Some(hostname) = &image.hostname {
                        details.push_str(&format!(" · {hostname}"));
                    }
                    details.push_str(&format!(" · {:.1} MiB", image.bytes as f64 / 1024_f64.powi(2)));
                    let targets = self.targets.as_ref().filter(|(player,_)| *player == index);
                    let written = self.confirmed_writes.contains(&index);
                    column().gap_2()
                        .child(row()
                            .child(column().flex_1().min_w_0()
                                .child(label(format!("{} · {}", image.name, image.filename)))
                                .child(muted(cx).child(details))
                                .when(written, |view| view.child(label("Card verified and ejected"))))
                            .child(Button::new(("scan",index)).outline()
                                .label(if targets.is_some() {"Refresh"} else if written {"Write another card"} else {"Choose SD card"})
                                .disabled(self.busy())
                                .on_click(cx.listener(move |wizard,_,_,cx| wizard.scan_cards(index,cx)))))
                        .when_some(targets, |view,(_,cards)| {
                            view.child(muted(cx).child(if cards.is_empty() {
                                "No writable removable cards found. Insert a card and refresh."
                            } else {
                                "USB drives may also appear. Check the disk and capacity carefully."
                            })).children(cards.iter().enumerate().map(|(n,card)| {
                                let small = card.bytes < image.bytes;
                                let card = card.clone();
                                row().child(label(card.label()).flex_1())
                                    .child(Button::new(("target",n)).danger()
                                        .label(if small {"Too small"} else {"Erase and write…"})
                                        .disabled(self.busy() || small)
                                        .on_click(cx.listener(move |wizard,_,window,cx| wizard.confirm_card(index,card.clone(),window,cx))))
                            }))
                        })
                }))
                .child(muted(cx).child(if self.players.len() > 1 && self.connection == Connection::Wifi {
                    "Flash each image to a separate card. The exported images contain the Wi-Fi access key."
                } else {
                    "Flash each image to a separate card."
                }));
        }
        let network = if self.players.len() == 1 {
            "Offline playback".into()
        } else {
            match self.connection {
                Connection::Ethernet => "Ethernet · DHCP".into(),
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
            .child(
                card(cx)
                    .child(label("Players"))
                    .children(self.players.iter().map(|player| {
                        column()
                            .child(label(format!(
                                "{} · {}",
                                player.name.read(cx).value(),
                                player.board.label()
                            )))
                            .when_some(player.video.as_ref(), |view, video| {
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
                    .child(label("Image files"))
                    .children(self.boards().filter_map(|board| {
                        self.bases.get(&board).map(|path| {
                            column()
                                .child(label(format!("{} base image", board.label())))
                                .child(muted(cx).child(path.display().to_string()))
                        })
                    }))
                    .when_some(self.destination.as_deref(), |view, path| {
                        view.child(
                            column()
                                .child(label("Export folder"))
                                .child(muted(cx).child(path.display().to_string())),
                        )
                    }),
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
            Step::Review if self.progress.is_some() => "Creating images…".into(),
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
                    .child(muted(cx).flex_1().min_w_0().children(self.progress.clone()))
                    .when(self.result.is_none(), |view| {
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
        let body = match self.step {
            Step::Players => self.players_view(cx),
            Step::Network => self.network_view(cx),
            Step::Files => self.files_view(cx),
            Step::Review => self.review_view(cx),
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
                                    .child(body),
                            ),
                    )
                    .child(self.footer(cx)),
            )
    }
}
