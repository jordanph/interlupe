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
            Some("Only test if you’re nearby. macOS requires Location Services to show network names. If this network is available, your Mac will disconnect from Wi-Fi and try the password. You may need to reconnect manually."),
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
                let result = match request_wifi_access().await {
                    Ok(()) => cx.background_spawn(async move { join(&wifi) }).await,
                    Err(message) => Err(message),
                };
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

pub(super) async fn request_wifi_access() -> Result<(), &'static str> {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn wifi_permission(request: bool) -> i32;
        }
        // Stay on GPUI's foreground executor while the system prompt is open.
        // Bound the wait in case macOS never presents the prompt.
        for attempt in 0..240 {
            // SAFETY: Only called on the main thread by the window task.
            let status = unsafe { wifi_permission(attempt == 0) };
            if status != 7 {
                return join_result(status);
            }
            gpui::Timer::after(std::time::Duration::from_millis(250)).await;
        }
        join_result(7)
    }
    #[cfg(not(target_os = "macos"))]
    Err("Wi-Fi testing requires macOS.")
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

pub(super) fn join_result(status: i32) -> Result<(), &'static str> {
    match status {
        0 => Ok(()),
        1 => Err("Wi-Fi is unavailable. Check that Wi-Fi is on."),
        2 => Err("Your Mac couldn’t scan for Wi-Fi networks."),
        3 => Err("Network not found. Check the name, range and hidden network setting."),
        4 => {
            Err("This network was found, but no 2.4 GHz WPA2 Personal access point was available.")
        }
        6 => Err(
            "macOS hid the network names. Allow the installer in System Settings → Privacy & Security → Location Services.",
        ),
        7 => Err(
            "Location permission is still pending. Respond to the macOS prompt before retrying.",
        ),
        _ => Err("Your Mac couldn’t join. Check the password and signal strength."),
    }
}

#[test]
fn only_confirmed_association_passes() {
    assert_eq!(join_result(0), Ok(()));
    for code in [1, 2, 3, 4, 5, 6, 7, -1] {
        assert!(join_result(code).is_err());
    }
}
