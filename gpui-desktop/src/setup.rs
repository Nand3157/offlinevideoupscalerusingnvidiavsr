use crate::services::{self, Event};
use gpui::{
    App, Bounds, Context, TitlebarOptions, WindowBounds, WindowOptions, div, prelude::*, px, rgb,
    size,
};
use gpui_platform::application;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

struct Setup {
    rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    exit_code: Arc<AtomicI32>,
    status: String,
    progress: f64,
    started: Instant,
    finished: Option<Instant>,
    failed: bool,
}

impl Setup {
    fn new(cx: &mut Context<Self>, nv: bool, ff: bool, exit_code: Arc<AtomicI32>) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        thread::spawn(move || {
            let result =
                services::install_tools(services::load_tools(), nv, ff, &worker_cancel, &tx);
            let result = if worker_cancel.load(Ordering::SeqCst) {
                Err("Download cancelled.".into())
            } else {
                result.map(|_| "Tools installed.".into())
            };
            let _ = tx.send(Event::Finished(result));
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let updated = this.update(cx, |this, cx| {
                    let mut changed = this.progress < 0.;
                    while let Ok(event) = this.rx.try_recv() {
                        changed = true;
                        match event {
                            Event::Log(s) if !this.cancel.load(Ordering::SeqCst) => this.status = s,
                            Event::Progress(p) => this.progress = p,
                            Event::Finished(result) => {
                                let cancelled = this.cancel.load(Ordering::SeqCst);
                                this.failed = result.is_err() && !cancelled;
                                this.exit_code.store(
                                    if cancelled {
                                        2
                                    } else if this.failed {
                                        1
                                    } else {
                                        0
                                    },
                                    Ordering::SeqCst,
                                );
                                this.status = result.unwrap_or_else(|e| e);
                                this.finished = Some(Instant::now());
                            }
                            _ => (),
                        }
                    }
                    if !this.failed
                        && this
                            .finished
                            .is_some_and(|t| t.elapsed() > Duration::from_millis(700))
                    {
                        cx.quit();
                    }
                    if changed {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            rx,
            cancel,
            exit_code,
            status: "Preparing tool downloads…".into(),
            progress: -1.,
            started: Instant::now(),
            finished: None,
            failed: false,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.finished.is_some() {
            cx.quit();
            true
        } else {
            self.cancel.store(true, Ordering::SeqCst);
            self.status = "Cancelling and cleaning up…".into();
            self.progress = -1.;
            cx.notify();
            false
        }
    }
}

impl Render for Setup {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stopping = self.cancel.load(Ordering::SeqCst);
        let label = if self.finished.is_some() {
            "Close"
        } else if stopping {
            "Cancelling…"
        } else {
            "Cancel download"
        };
        let indeterminate = self.progress < 0. && self.finished.is_none();
        let fraction = if indeterminate {
            0.45 + 0.3 * (self.started.elapsed().as_secs_f64() * 3.).sin()
        } else {
            (self.progress / 100.).clamp(0., 1.)
        };
        div()
            .size_full()
            .bg(gpui::linear_gradient(
                135.,
                gpui::linear_color_stop(gpui::rgba(0x0d1536ff), 0.),
                gpui::linear_color_stop(gpui::rgba(0x07131fff), 1.),
            ))
            .text_color(rgb(0xf2f7ff))
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(div().text_2xl().child("VSR Studio · Tool setup"))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0xa9bbd8))
                    .child("Downloading and extracting the selected local tools."),
            )
            .child(div().text_sm().child(self.status.clone()))
            .child(
                div()
                    .w_full()
                    .h(px(12.))
                    .rounded_full()
                    .bg(gpui::rgba(0xffffff30))
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(gpui::rgba(0x8be9dcff))
                            .w(gpui::relative(fraction as f32)),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(0xa9bbd8))
                    .child(if indeterminate {
                        "Working…".into()
                    } else {
                        format!("{:.0}%", self.progress)
                    }),
            )
            .child(
                div()
                    .id("cancel-setup")
                    .px_4()
                    .py_2()
                    .rounded_lg()
                    .bg(gpui::rgba(0xffffff30))
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close(cx);
                    })),
            )
    }
}

pub fn run(nv: bool, ff: bool) -> ! {
    let code = Arc::new(AtomicI32::new(1));
    let result = code.clone();
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(520.), px(300.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("VSR Studio tool setup".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let setup = cx.new(|cx| Setup::new(cx, nv, ff, code.clone()));
                let weak = setup.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.update(cx, |setup, cx| setup.close(cx)).unwrap_or(true)
                });
                setup
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
    std::process::exit(result.load(Ordering::SeqCst));
}
