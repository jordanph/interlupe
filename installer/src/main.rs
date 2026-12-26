mod downloads;
mod flash;
mod image;
mod installations;
mod provision;
mod updates;
mod wizard;

use gpui::{
    AppContext, Application, AssetSource, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions,
    WindowBounds, WindowOptions, actions, px, size,
};
use gpui_component::Root;

const TITLE: &str = "Video Sync Installer";

actions!(installer, [Quit]);

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok(match path {
            "icons/check.svg" => Some(std::borrow::Cow::Borrowed(include_bytes!(
                "../icons/check.svg"
            ))),
            _ => None,
        })
    }

    fn list(&self, _: &str) -> anyhow::Result<Vec<gpui::SharedString>> {
        Ok(vec![])
    }
}

fn main() {
    flash::handle_helper();
    Application::new().with_assets(Assets).run(|cx| {
        gpui_component::init(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus(vec![Menu {
            name: TITLE.into(),
            items: vec![MenuItem::action("Quit Video Sync Installer", Quit)],
        }]);
        let bounds = Bounds::centered(None, size(px(1070.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(660.), px(560.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(TITLE.into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let wizard = cx.new(|cx| wizard::Wizard::startup(window, cx));
                let weak = wizard.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.upgrade().is_none_or(|wizard| !wizard.read(cx).busy())
                });
                let weak = wizard.downgrade();
                cx.on_action(move |_: &Quit, cx| {
                    if weak.upgrade().is_none_or(|wizard| !wizard.read(cx).busy()) {
                        cx.quit();
                    }
                });
                cx.new(|cx| Root::new(wizard, window, cx))
            },
        )
        .expect("open Video Sync Installer window");
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
