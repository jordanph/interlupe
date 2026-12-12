use gpui::PromptLevel;

use super::*;

impl Wizard {
    pub(super) fn offer_wifi_test(
        &mut self,
        next: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wifi = self.wifi(cx);
        window.blur();
        let answer = window.prompt(
            PromptLevel::Info,
            &format!("Test Wi-Fi for “{}”?", wifi.ssid),
            Some("Only test if you’re nearby. If your Mac finds this 2.4 GHz WPA2 network, it will disconnect from Wi-Fi and try to join with the password you entered. You may need to reconnect to your previous network manually."),
            &["Skip Test", "Test Wi-Fi", "Cancel"],
            cx,
        );
        self.dialog_open = true;
        cx.notify();
        cx.spawn_in(window, async move |wizard, cx| {
            let choice = answer.await.ok();
            if choice == Some(1) {
                if wizard
                    .update(cx, |wizard, cx| {
                        wizard.error = None;
                        wizard.progress = Some("Testing Wi-Fi…".into());
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
                let result = cx.background_spawn(async move { join(&wifi) }).await;
                if let Err(message) = result {
                    let _ = wizard.update(cx, |wizard, cx| {
                        wizard.dialog_open = false;
                        wizard.progress = None;
                        wizard.error = Some(format!("{message} Select Continue to retry or skip."));
                        cx.notify();
                    });
                    return;
                }
                let Ok(done) = cx.update(|window, cx| {
                    window.prompt(
                        PromptLevel::Info,
                        "Wi-Fi test passed",
                        Some("Your Mac joined the network using the details you entered."),
                        &["Continue"],
                        cx,
                    )
                }) else {
                    return;
                };
                let _ = done.await;
            }
            let _ = cx.update(|window, cx| {
                let _ = wizard.update(cx, |wizard, cx| {
                    wizard.dialog_open = false;
                    wizard.progress = None;
                    if matches!(choice, Some(0 | 1)) {
                        wizard.enter_step(next, window, cx);
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
}

#[cfg(target_os = "macos")]
fn join(wifi: &Wifi) -> Result<(), &'static str> {
    unsafe extern "C" {
        fn test_wifi(
            name: *const u8,
            name_len: usize,
            password: *const u8,
            password_len: usize,
            hidden: bool,
        ) -> i32;
    }
    // SAFETY: Both UTF-8 slices remain valid for the synchronous call. CoreWLAN
    // receives copies and the bridge retains neither pointer.
    let status = unsafe {
        test_wifi(
            wifi.ssid.as_ptr(),
            wifi.ssid.len(),
            wifi.password.as_ptr(),
            wifi.password.len(),
            wifi.hidden,
        )
    };
    join_result(status)
}

#[cfg(not(target_os = "macos"))]
fn join(_: &Wifi) -> Result<(), &'static str> {
    Err("Wi-Fi testing requires macOS.")
}

fn join_result(status: i32) -> Result<(), &'static str> {
    match status {
        0 => Ok(()),
        1 => Err("Wi-Fi is unavailable. Check that Wi-Fi is on."),
        2 => Err("Your Mac couldn’t scan for Wi-Fi networks."),
        3 => Err("Network not found. Check the name, range and hidden network setting."),
        4 => {
            Err("This network was found, but no 2.4 GHz WPA2 Personal access point was available.")
        }
        _ => Err("Your Mac couldn’t join. Check the password and signal strength."),
    }
}

#[test]
fn only_confirmed_association_passes() {
    assert_eq!(join_result(0), Ok(()));
    for code in [1, 2, 3, 4, 5, -1] {
        assert!(join_result(code).is_err());
    }
}
