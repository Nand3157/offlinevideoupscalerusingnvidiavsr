#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod core;
mod media;
mod services;
mod setup;
mod ui;

use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;

fn main() {
    std::panic::set_hook(Box::new(|panic| {
        let dir = services::root();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("gpui-crash.log"), panic.to_string());
    }));
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--setup-tools-ui") {
        setup::run(
            args.iter().any(|a| a == "--nvenc"),
            args.iter().any(|a| a == "--ffmpeg"),
        );
    }
    if args.iter().any(|a| a == "--install-tools") {
        let nv = args.iter().any(|a| a == "--nvenc");
        let ff = args.iter().any(|a| a == "--ffmpeg");
        let (tx, _rx) = std::sync::mpsc::channel();
        let result = services::install_tools(
            services::load_tools(),
            nv,
            ff,
            &std::sync::atomic::AtomicBool::new(false),
            &tx,
        );
        if let Err(error) = result {
            let _ = std::fs::create_dir_all(services::root());
            let _ = std::fs::write(services::root().join("tool-install-error.txt"), error);
            std::process::exit(1);
        }
        std::process::exit(0);
    }
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.), px(850.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("VSR Studio GPUI".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let studio = cx.new(ui::Studio::new);
                studio.update(cx, |studio, cx| studio.attach_dimension_focus(window, cx));
                let weak = studio.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.update(cx, |studio, cx| studio.request_close(cx))
                        .unwrap_or(true)
                });
                studio
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
