#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ads;
mod app;
mod bots;
mod business;
mod calls;
mod chats;
mod editor;
mod export;
mod gifts;
mod groups;
mod kit;
mod media;
mod messages;
mod people;
mod premium;
mod search;
mod settings;
mod stars;
mod stickers;
mod stories;
mod suggest;
mod telegram;
mod ui;

use crate::kit::lang::t;
use crate::{
    app::{accounts, hidden, layout, login, outside, restart, tray},
    calls::call_helper,
    kit::{emoji, input},
    media::attach,
};
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use std::borrow::Cow;

/// Prints warnings of the libraries to the terminal.
struct Warnings;

impl log::Log for Warnings {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        let text = record.args().to_string();
        // Graphics debugging tools are absent on most computers, and that is fine.
        let harmless = text.contains("0x887A002D")
            || text.contains("DXGI debug interface")
            // The last words of a notification that has just been closed
            || text.starts_with("handling ") && text.ends_with("window not found");
        if self.enabled(record.metadata()) && !harmless {
            eprintln!("{}: {text}", record.target());
        }
    }

    fn flush(&self) {}
}

fn main() {
    if std::env::args().nth(1).is_some_and(|arg| arg == call_helper::FLAG) {
        return call_helper::run();
    }
    let said = |word: &str| outside::words().any(|arg| arg == word);
    if said(tray::QUIT) {
        std::process::exit(if tray::finish_other() { 0 } else { 1 });
    }
    restart::wait();
    app::home::ready();
    if log::set_logger(&Warnings).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    // `--demo` or `--demo=<chat id>` shows made-up chats and never touches the network.
    let demo = outside::words().find_map(|arg| {
        let rest = arg.strip_prefix("--demo")?;
        Some(rest.strip_prefix('=').and_then(|id| id.parse().ok()))
    });
    // `--tray` lets the made-up chats have an icon near the clock too.
    let with_tray = demo.is_none() || said("--tray");
    // `-- <link>` opens a link, in the copy that runs already if there is one.
    let link = outside::given(std::env::args()).or_else(|| outside::sent(std::env::args()));
    if with_tray && tray::wake_other(link.as_deref()) {
        return;
    }
    link.into_iter().for_each(outside::wait);
    #[cfg(not(debug_assertions))]
    if demo.is_none() {
        tray::keep_errors();
    }
    let by_windows = said(tray::BY_WINDOWS);
    // `--photo=<path>` opens the made-up chats with that photo or video ready to be sent.
    let photos: Vec<_> = std::env::args()
        .filter_map(|arg| Some(attach::Source::File(arg.strip_prefix("--photo=")?.into())))
        .collect();
    std::thread::spawn(attach::clean_up);
    gpui_platform::application().run(move |cx: &mut App| {
        cx.text_system()
            .add_fonts(vec![
                Cow::Borrowed(include_bytes!("../assets/fonts/OpenSans-Regular.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/OpenSans-SemiBold.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/fonts/OpenSans-Italic.ttf").as_slice()),
                Cow::Borrowed(include_bytes!("../assets/emoji/emoji-space.ttf").as_slice()),
            ])
            .expect("bundled fonts are valid");
        // A family in the settings that Windows does not have is not written in.
        kit::theme::font::learn(cx.text_system().all_font_names());
        app::taskbar::introduce(cx);
        app::keys::bind(cx);
        // windowDefaultWidth/Height and windowMinWidth/Height
        let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        let mut options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(380.), px(480.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Rustgram".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: !hidden::on(),
            show: !hidden::on(),
            ..Default::default()
        };
        // The automatic night mode asks whether Windows is dark.
        kit::theme::note_system(cx.window_appearance());
        let layout = if demo.is_some() {
            layout::Layout::for_demo()
        } else {
            layout::Layout::load()
        };

        layout.place(&mut options, cx);
        let in_tray = by_windows && !layout.start_open && !layout.no_tray && !layout.no_tray_icon;
        if in_tray {
            (options.focus, options.show) = (false, false);
            tray::started_hidden();
        }
        let size = options.window_bounds.map_or(bounds.size, |bounds| bounds.get_bounds().size);
        let opened = cx.open_window(options, move |window, cx| {
            emoji::warm_up(window.scale_factor());
            cx.new(|cx| {
                let mut shell = accounts::Shell::new(demo.is_some(), window, cx);
                cx.observe_window_appearance(window, |shell: &mut accounts::Shell, window, cx| {
                    kit::theme::note_system(window.appearance());
                    shell.view().update(cx, |app, cx| app.theme_follow_system(cx));
                })
                .detach();
                if let Some(open) = demo {
                    // `--accounts` adds one more made-up account.
                    if std::env::args().any(|arg| arg == "--accounts") {
                        shell.add_demo(window, cx);
                    }
                    shell.view().update(cx, |app, cx| {
                    app.show_demo(open, window, cx);
                    app.attach(photos, window, cx);
                    // `--story=<path>` prepares a story out of a photo or video.
                    let story = std::env::args()
                        .find_map(|arg| Some(arg.strip_prefix("--story=")?.into()));
                    if let Some(path) = story {
                        app.prepare_story(path, String::new(), window, cx);
                    }
                    // `--password` shows the page where the password is asked for.
                    if std::env::args().any(|arg| arg == "--password") {
                        app.login = Some(login::Login::Password {
                            input: cx.new(|cx| input::TextInput::new(t("lng_connection_password_ph"), cx).masked()),
                            hint: "кличка кота".into(),
                            error: None,
                            email: Some("a***@example.com".into()),
                        });
                    }
                    // `--enter` shows how to sign in with a phone number.
                    if std::env::args().any(|arg| arg == "--enter") {
                        app.enter_by_phone(window, cx);
                    }
                    // `--picture=<path>` chooses a profile picture.
                    let picture =
                        std::env::args().find_map(|arg| Some(arg.strip_prefix("--picture=")?.into()));
                    if let Some(path) = picture {
                        app.open_settings(window, cx);
                        app.use_picture(path, Default::default(), window, cx);
                    }
                    // `--room` joins a made-up group call, `--room=list` without a film.
                    let quiet = std::env::args().any(|arg| arg == "--room=list");
                    if quiet || std::env::args().any(|arg| arg == "--room") {
                        app.join_room(12, cx);
                        if quiet {
                            app.close_films(cx);
                        }
                    }
                    // `--link` is in a made-up call by link; `made`, `join` and
                    // `invited` after `=` show the ways into it.
                    let link = std::env::args()
                        .find_map(|arg| Some(arg.strip_prefix("--link")?.trim_start_matches('=').to_string()));
                    if let Some(what) = link {
                        app.show_demo_link(&what, window, cx);
                    }
                    // `--premium=` and a link opens what it leads to.
                    let link = std::env::args().find_map(|arg| Some(arg.strip_prefix("--premium=")?.to_string()));
                    if let Some(link) = link {
                        app.premium_demo_open(link, window, cx);
                    }
                    // `--call` shows a made-up incoming call, `--call=video` one with
                    // pictures.
                    let video = std::env::args().any(|arg| arg == "--call=video");
                    if video || std::env::args().any(|arg| arg == "--call") {
                        app.show_demo_call(video, cx);
                    }
                    // `--programs` shows the menu «Open with» with made-up ones.
                    if std::env::args().any(|arg| arg == "--programs") {
                        app.show_demo_programs(cx);
                    }
                    });
                    // `--notify` shows notifications about the made-up chats,
                    // `--notify=more` the rarer kinds of them.
                    let more = std::env::args().any(|arg| arg == "--notify=more");
                    if more || std::env::args().any(|arg| arg == "--notify") {
                        for view in shell.views().cloned().collect::<Vec<_>>().into_iter().rev() {
                            view.update(cx, |app, cx| app.show_demo_toasts(more, cx));
                        }
                    }
                } else {
                    shell.connect(cx);
                }
                if with_tray {
                    shell.start_tray(window, cx);
                }
                shell.start_lock(window, cx);
                // `--crashed` shows what is told after a run that has broken off.
                let made_up = demo.is_some() && said("--crashed");
                shell.view().clone().update(cx, |app, cx| app.tell_crash(made_up, window, cx));
                shell.follow_outside(window, cx);
                shell
            })
        });
        if hidden::on() && !in_tray {
            cx.spawn(async move |cx| {
                let Ok(window) = opened.await else { return };
                app::rooms::hide_away(window, (size.width.as_f32(), size.height.as_f32()), cx);
            })
            .detach();
        } else {
            opened.detach_and_log_err(cx);
        }
        // When Windows ends its session, nothing after `run` is reached.
        cx.on_app_quit(|_| async { app::crash::ended() }).detach();
        // Notifications have windows too, and they come and go.
        cx.on_window_closed(|cx, _| {
            let main = |window: gpui::AnyWindowHandle| window.downcast::<accounts::Shell>().is_some();
            if !cx.windows().into_iter().any(main) {
                cx.quit();
            }
        })
        .detach();
        if !hidden::on() {
            cx.activate(true);
        }
    });
    app::crash::ended();
}
