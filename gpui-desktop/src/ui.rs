use crate::{
    core::{self, Options},
    services::{self, EncodeProgress, Event, History, Job, Picker, Preset, QueueStep, Tools},
};
use gpui::{
    Animation, AnimationExt, Bounds, ClipboardItem, Context, DragMoveEvent, ExternalPaths,
    FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, ObjectFit, Pixels, SharedString,
    SpringAnimation, SpringConfig, Subscription, Window, canvas, div, img, prelude::*, px, rgb,
};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const PAGES: [&str; 8] = [
    "Queue",
    "Export settings",
    "Video quality",
    "Compare frames",
    "Combine",
    "Performance",
    "Presets",
    "Tools",
];
const NAV_GROUPS: [(&str, &[usize]); 3] = [
    ("WORKFLOW", &[0, 1, 2, 3]),
    ("OUTPUT", &[4, 6]),
    ("SYSTEM", &[5, 7]),
];
#[derive(Clone, Copy)]
struct Theme {
    name: &'static str,
    back_a: u32,
    back_b: u32,
    glow1: u32,
    glow2: u32,
    panel: u32,
    accent: u32,
    on_accent: u32,
    fg: u32,
    muted: u32,
    light: bool,
}
const THEMES: [Theme; 4] = [
    Theme {
        name: "Midnight",
        back_a: 0x0d1536,
        back_b: 0x07131f,
        glow1: 0x5478ff,
        glow2: 0x17c9b2,
        panel: 0x1b2947,
        accent: 0x8be9dc,
        on_accent: 0x08202a,
        fg: 0xf2f7ff,
        muted: 0xa9bbd8,
        light: false,
    },
    Theme {
        name: "Ember",
        back_a: 0x2b1238,
        back_b: 0x140a1e,
        glow1: 0xff7a4d,
        glow2: 0xc04bff,
        panel: 0x3b2247,
        accent: 0xffc09a,
        on_accent: 0x2c1206,
        fg: 0xfff5ee,
        muted: 0xd8bfd0,
        light: false,
    },
    Theme {
        name: "Lagoon",
        back_a: 0x07314c,
        back_b: 0x051324,
        glow1: 0x1fa8ff,
        glow2: 0x18e0b4,
        panel: 0x123351,
        accent: 0x7fe3ff,
        on_accent: 0x052232,
        fg: 0xeffaff,
        muted: 0xa6c8dc,
        light: false,
    },
    Theme {
        name: "Frost",
        back_a: 0xdbe7ff,
        back_b: 0xf9e7f2,
        glow1: 0x8fb6ff,
        glow2: 0xffb1dc,
        panel: 0xffffff,
        accent: 0x0a6cff,
        on_accent: 0xffffff,
        fg: 0x101d30,
        muted: 0x4f6078,
        light: true,
    },
];

/// Color from 0xRRGGBB plus an alpha from 0 to 1.
fn alpha(color: u32, a: f32) -> gpui::Rgba {
    let a = (a.clamp(0., 1.) * 255.).round() as u32;
    gpui::rgba((color << 8) | a)
}
#[derive(Clone)]
enum Action {
    Auto(&'static str),
    Fallback,
    Page(usize),
    Select(usize),
    Move(usize, i32),
    Remove(usize),
    AddFiles,
    AddFolder,
    Output,
    Export(bool),
    Cancel,
    Copy,
    Field(&'static str, i32),
    Profile(usize),
    Theme,
    Tool(&'static str),
    Download,
    CheckGpu,
    Scan,
    Scene(usize, i32),
    Metrics,
    Frame(i32),
    Play,
    Zoom,
    Fullscreen,
    Merge(bool),
    Benchmark,
    SavePreset,
    ImportPreset,
    ApplyPreset(usize),
    ContentPreset(&'static str),
    DeletePreset(usize),
    ExportPreset(usize),
    History,
    Retry(usize),
    ClearLog,
    Info(&'static str),
}
#[derive(Clone)]
struct SliderDrag(&'static str);
struct SliderGhost;
impl Render for SliderGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
pub struct Studio {
    page: usize,
    theme: usize,
    jobs: Vec<Job>,
    selected: Option<usize>,
    options: Options,
    tools: Tools,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    cancel: Arc<AtomicBool>,
    busy: bool,
    picking: bool,
    scanning: bool,
    dimension_focus: [FocusHandle; 2],
    dimension_subscriptions: Vec<Subscription>,
    editing_dimension: Option<(&'static str, String, bool)>,
    progress: f64,
    queue_step: Option<QueueStep>,
    encode_progress: Option<EncodeProgress>,
    progress_clock: Instant,
    info_open: Option<&'static str>,
    status: String,
    log: String,
    presets: Vec<Preset>,
    history: Vec<History>,
    gpu: String,
    preflight: String,
    scene_source: String,
    metrics: String,
    frame: u64,
    loaded_frame: u64,
    requested_frame: u64,
    frames: u64,
    fps: f64,
    images: Option<(String, String)>,
    image_dir: tempfile::TempDir,
    zoom: usize,
    playing: bool,
    last_play: Instant,
    benchmark: Vec<String>,
}
impl Studio {
    fn progress_details(&self) -> Option<String> {
        let mut text = String::new();
        if let Some(step) = &self.queue_step {
            text = format!("File {} of {}", step.index, step.total);
        }
        if let Some(p) = &self.encode_progress {
            if !text.is_empty() {
                text.push_str("  ·  ");
            }
            text.push_str(p.phase);
            if let Some(percent) = p.percent {
                text.push_str(&format!(" {percent:.1}%"));
            } else if p.frames > 0 {
                text.push_str(&format!(" {} frames", p.frames));
            }
            if p.fps > 0. {
                text.push_str(&format!("  ·  {:.1} fps", p.fps));
            }
            if let Some(eta) = p.eta.filter(|n| n.is_finite() && *n > 0.) {
                let seconds = eta.ceil() as u64;
                text.push_str(&format!("  ·  ETA {:02}:{:02}:{:02}", seconds / 3600, (seconds / 60) % 60, seconds % 60));
            }
        }
        (!text.is_empty()).then_some(text)
    }
    pub fn attach_dimension_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (i, key) in ["width", "height"].into_iter().enumerate() {
            let handle = self.dimension_focus[i].clone();
            let sub = cx.on_blur(&handle, window, move |this, _, cx| {
                this.finish_dimension(key);
                cx.notify();
            });
            self.dimension_subscriptions.push(sub);
        }
    }

    fn dimensions(&self) -> (u32, u32) {
        let info = self.selected_job().map(|j| &j.info);
        if self.options.aspect == "fit" {
            if let Some(info) = info {
                return core::fit_dimensions(
                    self.options.width,
                    self.options.height,
                    info.width,
                    info.height,
                );
            }
        }
        (self.options.width, self.options.height)
    }

    fn finish_dimension(&mut self, key: &'static str) {
        if !self.editing_dimension.as_ref().is_some_and(|e| e.0 == key) {
            return;
        }
        let (_, text, _) = self.editing_dimension.take().unwrap();
        let Some(value) = text
            .parse::<u32>()
            .ok()
            .filter(|n| (16..=16384).contains(n))
        else {
            self.status = "Enter a dimension from 16 to 16384 pixels.".into();
            return;
        };
        let value = value / 2 * 2;
        let info = self
            .selected_job()
            .map(|j| (j.info.width, j.info.height))
            .unwrap_or((0, 0));
        let ratio = self.options.aspect == "fit" && info.0 > 0 && info.1 > 0;
        let even = |n: f64| ((n.round() as u32) / 2 * 2).clamp(16, 16384);
        if key == "width" {
            self.options.width = value;
            if ratio {
                self.options.height = even(value as f64 * info.1 as f64 / info.0 as f64);
            }
        } else {
            self.options.height = value;
            if ratio {
                self.options.width = even(value as f64 * info.0 as f64 / info.1 as f64);
            }
        }
        self.status = "Resolution updated.".into();
    }

    fn dimension_key(&mut self, key: &'static str, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if !self.editing_dimension.as_ref().is_some_and(|e| e.0 == key) {
            return;
        }
        let stroke = &event.keystroke;
        if stroke.key == "enter" {
            self.finish_dimension(key);
        } else if stroke.key == "escape" {
            self.editing_dimension = None;
        } else if let Some((_, text, replace)) = self.editing_dimension.as_mut() {
            if stroke.modifiers.control && stroke.key.eq_ignore_ascii_case("a") {
                *replace = true;
            } else if stroke.modifiers.control && stroke.key.eq_ignore_ascii_case("v") {
                if let Some(s) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
                    if *replace {
                        text.clear();
                    }
                    *replace = false;
                    text.push_str(&digits);
                }
            } else if stroke.key == "backspace" || stroke.key == "delete" {
                if *replace {
                    text.clear();
                } else {
                    text.pop();
                }
                *replace = false;
            } else if !stroke.modifiers.control && !stroke.modifiers.alt {
                if let Some(c) = stroke
                    .key_char
                    .as_ref()
                    .filter(|s| s.chars().all(|c| c.is_ascii_digit()))
                {
                    if *replace {
                        text.clear();
                    }
                    *replace = false;
                    if text.len() < 5 {
                        text.push_str(c);
                    }
                }
            }
        }
        cx.notify();
    }

    fn dimension_row(
        &self,
        key: &'static str,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dims = self.dimensions();
        let value = if index == 0 { dims.0 } else { dims.1 }.to_string();
        let value = self
            .editing_dimension
            .as_ref()
            .filter(|e| e.0 == key)
            .map(|e| e.1.clone())
            .unwrap_or(value);
        let handle = self.dimension_focus[index].clone();
        div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(self.row_surface())
            .border_1()
            .border_color(self.faint_edge())
            .child(div().flex_1().text_sm().child(if index == 0 {
                "Custom width"
            } else {
                "Custom height"
            }))
            .child(
                div()
                    .id(format!("{key}-input"))
                    .track_focus(&handle)
                    .w(px(110.))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(self.raised())
                    .border_1()
                    .border_color(self.glass_edge())
                    .text_center()
                    .text_color(rgb(self.accent()))
                    .cursor_text()
                    .child(value.clone())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some((old, _, _)) = this.editing_dimension.as_ref() {
                            let old = *old;
                            if old != key {
                                this.finish_dimension(old);
                            }
                        }
                        window.focus(&this.dimension_focus[index], cx);
                        this.editing_dimension = Some((key, value.clone(), true));
                        cx.notify();
                    }))
                    .on_key_down(
                        cx.listener(move |this, event, _, cx| this.dimension_key(key, event, cx)),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(self.muted()))
                    .child("px · Enter to apply"),
            )
    }
    fn slider_spec(&self, key: &'static str) -> Option<(f64, f64, f64)> {
        Some(match key {
            "vsr" => (1., 4., 1.),
            "strength" => (0., 1., 0.1),
            "cq" => (0., if self.options.codec == "av1" { 63. } else { 51. }, 1.),
            "bitrate" => (1000., 200000., 1000.),
            "maxrate" => (0., 200000., 1000.),
            "lookahead" => (0., 32., 1.),
            "gop" => (0., 10000., 10.),
            "audio_rate" => (32., 1024., 32.),
            "denoise" => (0., 10., 0.5),
            "deband" => (0., 31., 1.),
            "scene_threshold" => (1., 100., 1.),
            "start" => (0., 86400., 5.),
            "length" => (5., 120., 5.),
            "compare" => (0., self.frames.saturating_sub(1).max(1) as f64, 1.),
            _ => return None,
        })
    }
    fn slider_value(&self, key: &'static str) -> f64 {
        let o = &self.options;
        match key {
            "vsr" => o.quality as f64,
            "strength" => o.strength,
            "cq" => o.cq,
            "bitrate" => o.bitrate as f64,
            "maxrate" => o.maxrate as f64,
            "lookahead" => o.lookahead as f64,
            "gop" => o.gop as f64,
            "audio_rate" => o.audio_bitrate as f64,
            "denoise" => o.denoise,
            "deband" => o.deband as f64,
            "scene_threshold" => o.scene_threshold,
            "start" => o.start,
            "length" => o.length,
            "compare" => self.frame as f64,
            _ => 0.,
        }
    }
    fn set_slider(&mut self, key: &'static str, fraction: f64) {
        let Some((min, max, step)) = self.slider_spec(key) else {
            return;
        };
        let raw = min + fraction.clamp(0., 1.) * (max - min);
        let value = (min + ((raw - min) / step).round() * step).clamp(min, max);
        if key == "compare" {
            self.playing = false;
            self.frame = value.round().clamp(0., self.frames.saturating_sub(1) as f64) as u64;
            return;
        }
        let o = &mut self.options;
        o.auto_mask &= !Self::auto_flag(key);
        match key {
            "vsr" => o.quality = value.round() as u32,
            "strength" => o.strength = value,
            "cq" => o.cq = value,
            "bitrate" => o.bitrate = value.round() as u32,
            "maxrate" => o.maxrate = value.round() as u32,
            "lookahead" => o.lookahead = value.round() as u32,
            "gop" => o.gop = value.round() as u32,
            "audio_rate" => o.audio_bitrate = value.round() as u32,
            "denoise" => o.denoise = value,
            "deband" => o.deband = value.round() as u32,
            "scene_threshold" => o.scene_threshold = value,
            "start" => o.start = value,
            "length" => o.length = value,
            _ => (),
        }
    }
    fn slider_from_x(&mut self, key: &'static str, x: Pixels, bounds: Bounds<Pixels>) {
        let width = f32::from(bounds.size.width);
        if width <= 0. {
            return;
        }
        let fraction = ((f32::from(x) - f32::from(bounds.origin.x)) / width) as f64;
        self.set_slider(key, fraction);
    }
    fn slider(
        &self,
        key: &'static str,
        value: String,
        automatic: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.slider_bar(key, value, automatic, 260., cx)
    }
    fn slider_bar(
        &self,
        key: &'static str,
        value: String,
        automatic: bool,
        track_w: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (min, max, _) = self.slider_spec(key).unwrap_or((0., 1., 1.));
        let fraction = ((self.slider_value(key) - min) / (max - min).max(f64::EPSILON))
            .clamp(0., 1.) as f32;
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let accent = self.accent();
        let track_w = track_w;
        const THUMB: f32 = 14.;
        let track = div()
            .id(format!("{key}-slider"))
            .relative()
            .w(px(track_w))
            .h(px(22.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, {
                let bounds = bounds.clone();
                cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                    if let Some(b) = bounds.get() {
                        this.slider_from_x(key, event.position.x, b);
                        if key == "compare" && !this.busy {
                            this.load_frame();
                        }
                        cx.notify();
                    }
                })
            })
            .on_drag(SliderDrag(key), |_, _, _, cx| cx.new(|_| SliderGhost))
            .on_drag_move::<SliderDrag>(cx.listener(
                move |this, event: &DragMoveEvent<SliderDrag>, _window, cx| {
                    if event.drag(cx).0 == key {
                        this.slider_from_x(key, event.event.position.x, event.bounds);
                        if key == "compare" && !this.busy {
                            this.load_frame();
                        }
                        cx.notify();
                    }
                },
            ))
            .child(
                canvas(
                    move |b, _, _| bounds.set(Some(b)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(8.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(alpha(0xffffff, if self.light() { 0.40 } else { 0.18 })),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(8.))
                    .h(px(6.))
                    .w(px(fraction * (track_w - THUMB) + THUMB / 2.))
                    .rounded_full()
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(alpha(accent, 1.), 0.),
                        gpui::linear_color_stop(alpha(accent, 0.62), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(fraction * (track_w - THUMB)))
                    .top(px(4.))
                    .w(px(THUMB))
                    .h(px(THUMB))
                    .rounded_full()
                    .bg(alpha(0xffffff, 0.96))
                    .border_1()
                    .border_color(alpha(accent, 0.9))
                    .shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(2.), alpha(accent, 0.55).into())
                            .blur_radius(px(10.)),
                    ]),
            );
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(track)
            .child(
                div()
                    .min_w(px(88.))
                    .text_center()
                    .text_sm()
                    .text_color(rgb(accent))
                    .child(if automatic { "Auto".to_string() } else { value }),
            )
    }
    fn auto_flag(key: &str) -> u32 {
        match key {
            "vsr" => core::AUTO_VSR,
            "strength" => core::AUTO_STRENGTH,
            "cq" => core::AUTO_CQ,
            "deint" => core::AUTO_DEINT,
            "denoise" => core::AUTO_DENOISE,
            "deband" => core::AUTO_DEBAND,
            "scenes" => core::AUTO_SCENES,
            _ => 0,
        }
    }
    pub fn request_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy {
            self.cancel.store(true, Ordering::SeqCst);
            self.playing = false;
            self.status = "Stopping the current task. Close again when it finishes.".into();
            cx.notify();
            false
        } else {
            true
        }
    }
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (tx, rx) = mpsc::channel();
        let theme = services::read_json::<usize>("gpui-theme.json")
            .unwrap_or(0)
            .min(3);
        let mut studio = Self {
            page: 0,
            theme,
            jobs: vec![],
            selected: None,
            options: services::default_options(),
            tools: services::load_tools(),
            tx,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            busy: false,
            picking: false,
            scanning: false,
            dimension_focus: [cx.focus_handle(), cx.focus_handle()],
            dimension_subscriptions: Vec::new(),
            editing_dimension: None,
            progress: 0.,
            queue_step: None,
            encode_progress: None,
            progress_clock: Instant::now(),
            info_open: None,
            status: "Ready".into(),
            log: String::new(),
            presets: services::read_json("gpui-presets.json").unwrap_or_default(),
            history: services::read_json("gpui-history.json").unwrap_or_default(),
            gpu: String::new(),
            preflight: String::new(),
            scene_source: String::new(),
            metrics: String::new(),
            frame: 0,
            loaded_frame: u64::MAX,
            requested_frame: 0,
            frames: 1,
            fps: 24.,
            images: None,
            image_dir: tempfile::tempdir().expect("Create comparison cache"),
            zoom: 0,
            playing: false,
            last_play: Instant::now(),
            benchmark: vec![],
        };
        studio.refresh_gpu();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let updated = this.update(cx, |this, cx| {
                    let mut changed = false;
                    while let Ok(event) = this.rx.try_recv() {
                        changed = true;
                        match event {
                            Event::Picked(kind, paths) => {
                                this.picking = false;
                                this.handle_pick(kind, paths);
                            }
                            Event::PickError => {
                                this.picking = false;
                                this.status =
                                    "The file picker could not open. Please try again.".into();
                            }
                            Event::Scanned(paths) => {
                                this.scanning = false;
                                this.add_sources(paths);
                            }
                            Event::Log(s) => {
                                this.log.push_str(&s);
                                if this.log.len() > 180_000 {
                                    this.log = this
                                        .log
                                        .chars()
                                        .rev()
                                        .take(120_000)
                                        .collect::<String>()
                                        .chars()
                                        .rev()
                                        .collect();
                                }
                            }
                            Event::Progress(n) => this.progress = n,
                            Event::QueueStep(step) => {
                                this.progress = this.progress.max(step.base);
                                this.queue_step = Some(step);
                                this.encode_progress = None;
                            }
                            Event::EncodeProgress(p) => {
                                if let Some(percent) = p.percent {
                                    let overall = if let Some(step) = &this.queue_step {
                                        step.base + step.weight * percent / 100.
                                    } else { percent };
                                    this.progress = this.progress.max(overall.min(100.));
                                }
                                this.encode_progress = Some(p);
                            }
                            Event::Job(job) => {
                                if let Some(j) = this.jobs.iter_mut().find(|j| j.id == job.id) {
                                    *j = job;
                                }
                                this.history =
                                    services::read_json("gpui-history.json").unwrap_or_default();
                            }
                            Event::Metadata(id, m, info) => {
                                if let Some(j) = this.jobs.iter_mut().find(|j| j.id == id) {
                                    j.metadata = m;
                                    j.info = info;
                                }
                            }
                            Event::Tools(t) => {
                                this.tools = t;
                                this.refresh_gpu();
                            }
                            Event::Frames(a, b) => {
                                this.images = Some((a, b));
                                this.loaded_frame = this.requested_frame;
                            }
                            Event::CompareInfo(f, n) => {
                                this.fps = f;
                                this.frames = n;
                            }
                            Event::Scenes(s) => {
                                this.options.scenes = s;
                                this.options.scene_source = Some(this.scene_source.clone());
                                this.options.rate_mode = "quality".into();
                            }
                            Event::Metrics(s) => this.metrics = s,
                            Event::Gpu(s) => this.gpu = s,
                            Event::Preflight(s) => this.preflight = s,
                            Event::Benchmark(b) => this.benchmark = b,
                            Event::Finished(r) => {
                                this.busy = false;
                                let ok = r.is_ok();
                                if ok { this.progress = 100.; }
                                else if this.queue_step.is_none() { this.progress = 0.; }
                                this.status = r.unwrap_or_else(|e| {
                                    for j in &mut this.jobs {
                                        if j.status == "Encoding" || j.status == "Previewing" {
                                            j.status = "Stopped".into();
                                        }
                                    }
                                    e
                                });
                                if ok && this.page == 3 && !this.playing
                                    && this.loaded_frame != this.frame
                                {
                                    this.load_frame();
                                }
                            }
                        }
                    }
                    if this.playing
                        && this.page == 3
                        && !this.busy
                        && this.last_play.elapsed() > Duration::from_millis(200)
                    {
                        if this.frame + 1 >= this.frames {
                            this.playing = false;
                        } else {
                            this.frame = (this.frame + (this.fps / 5.).round().max(1.) as u64)
                                .min(this.frames - 1);
                            this.load_frame();
                        }
                        this.last_play = Instant::now();
                        changed = true;
                    }
                    if this.busy && this.queue_step.is_some()
                        && this.encode_progress.as_ref().is_none_or(|p| p.percent.is_none()) {
                        changed = true;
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
        studio
    }
    fn task(
        &mut self,
        work: impl FnOnce(Sender<Event>, Arc<AtomicBool>) -> Result<String, String> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.queue_step = None;
        self.encode_progress = None;
        self.progress = 0.;
        self.cancel.store(false, Ordering::SeqCst);
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        thread::spawn(move || {
            let r = work(tx.clone(), cancel);
            let _ = tx.send(Event::Finished(r));
        });
    }
    fn refresh_gpu(&mut self) {
        let tx = self.tx.clone();
        let tools = self.tools.clone();
        let preflight_tx = tx.clone();
        thread::spawn(move || {
            let _ = preflight_tx.send(Event::Preflight(services::preflight(&tools)));
        });
        thread::spawn(move || {
            let _ = tx.send(Event::Gpu(
                services::gpu().unwrap_or_else(|_| "NVIDIA telemetry unavailable".into()),
            ));
        });
    }
    fn selected_job(&self) -> Option<&Job> {
        self.selected.and_then(|i| self.jobs.get(i))
    }
    fn add_paths(&mut self, paths: Vec<PathBuf>) {
        if self.scanning || paths.is_empty() {
            return;
        }
        self.scanning = true;
        self.status = "Scanning selected videos…".into();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let mut sources = Vec::new();
            for p in paths {
                if p.is_dir() {
                    sources.extend(services::scan_folder(&p));
                } else {
                    sources.push(p.to_string_lossy().into_owned());
                }
            }
            sources.sort();
            let _ = tx.send(Event::Scanned(sources));
        });
    }

    fn add_sources(&mut self, sources: Vec<String>) {
        let mut probes = Vec::new();
        for source in sources {
            if self
                .jobs
                .iter()
                .any(|j| j.source.eq_ignore_ascii_case(&source))
            {
                continue;
            }
            let job = Job::new(source);
            if self.selected.is_none() {
                self.selected = Some(self.jobs.len());
            }
            probes.push((job.id.clone(), job.source.clone()));
            self.jobs.push(job);
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            for (id, path) in probes {
                if let Ok((metadata, info)) = services::metadata(&path) {
                    let _ = tx.send(Event::Metadata(id, metadata, info));
                }
            }
        });
        self.status = format!("{} videos in queue", self.jobs.len());
    }
    fn open_picker(&mut self, kind: Picker) {
        if self.picking || self.scanning {
            return;
        }
        self.picking = true;
        self.status = "Waiting for file selection…".into();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let dialog = rfd::FileDialog::new();
                match &kind {
                    Picker::Videos => dialog
                        .add_filter("Videos", &["mp4", "mkv", "mov", "webm"])
                        .pick_files()
                        .unwrap_or_default(),
                    Picker::Folder => dialog.pick_folder().into_iter().collect(),
                    Picker::Output(_, name) => dialog
                        .add_filter("Video", &["mkv", "mp4"])
                        .set_file_name(name)
                        .save_file()
                        .into_iter()
                        .collect(),
                    Picker::Tool(_) => dialog
                        .add_filter("Executable", &["exe"])
                        .pick_file()
                        .into_iter()
                        .collect(),
                    Picker::Merge(_) => dialog
                        .add_filter("Video", &["mkv", "mp4"])
                        .set_file_name("combined.mkv")
                        .save_file()
                        .into_iter()
                        .collect(),
                    Picker::SavePreset => dialog
                        .add_filter("JSON", &["json"])
                        .set_file_name("My preset.json")
                        .save_file()
                        .into_iter()
                        .collect(),
                    Picker::ImportPreset => dialog
                        .add_filter("JSON", &["json"])
                        .pick_file()
                        .into_iter()
                        .collect(),
                    Picker::ExportPreset(preset) => dialog
                        .set_file_name(format!("{}.json", preset.name))
                        .save_file()
                        .into_iter()
                        .collect(),
                }
            }));
            let _ = match result {
                Ok(paths) => tx.send(Event::Picked(kind, paths)),
                Err(_) => tx.send(Event::PickError),
            };
        });
    }

    fn handle_pick(&mut self, kind: Picker, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            self.status = "Selection cancelled.".into();
            return;
        }
        if matches!(kind, Picker::Videos | Picker::Folder) {
            self.add_paths(paths);
            return;
        }
        let p = &paths[0];
        match kind {
            Picker::Output(id, _) => {
                if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
                    job.target = p.to_string_lossy().into_owned();
                    job.status = "Queued".into();
                    job.result = None;
                }
                self.status = "Output path updated.".into();
            }
            Picker::Tool(kind) => {
                let path = p.to_string_lossy().into_owned();
                match kind {
                    "nvencc" => self.tools.nvencc = path,
                    _ => self.tools.ffmpeg = path,
                }
                self.status = services::write_json("tools.json", &self.tools)
                    .map(|_| "Tool path saved.".into())
                    .unwrap_or_else(|e| e);
                self.refresh_gpu();
            }
            Picker::Merge(normalize) if !self.busy => {
                let jobs: Vec<_> = self
                    .jobs
                    .iter()
                    .filter(|j| j.status == "Done" && j.result.is_some())
                    .cloned()
                    .collect();
                let tools = self.tools.clone();
                let path = p.to_string_lossy().into_owned();
                self.status = "Combining exports…".into();
                self.task(move |_, cancel| {
                    services::merge(&tools, &jobs, &path, normalize, &cancel)
                        .map(|p| format!("Combined video saved: {p}"))
                });
            }
            Picker::SavePreset => {
                let name = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.presets.retain(|v| v.name != name);
                self.presets.push(Preset {
                    name,
                    options: self.options.clone(),
                });
                self.status = services::write_json("gpui-presets.json", &self.presets)
                    .map(|_| "Preset saved.".into())
                    .unwrap_or_else(|e| e);
            }
            Picker::ImportPreset => {
                match std::fs::read(p)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Preset>(&b).ok())
                {
                    Some(v) if crate::core::args("in", "out.mkv", &v.options).is_ok() => {
                        self.presets.push(v);
                        let _ = services::write_json("gpui-presets.json", &self.presets);
                        self.status = "Preset imported.".into();
                    }
                    _ => self.status = "Invalid preset JSON or settings.".into(),
                }
            }
            Picker::ExportPreset(preset) => {
                self.status = serde_json::to_vec_pretty(&preset)
                    .map_err(|e| e.to_string())
                    .and_then(|data| std::fs::write(p, data).map_err(|e| e.to_string()))
                    .map(|_| "Preset exported.".into())
                    .unwrap_or_else(|e| e);
            }
            _ => (),
        }
    }

    fn load_frame(&mut self) {
        let Some(job) = self.selected_job().cloned() else {
            return;
        };
        let Some(target) = job.result.clone() else {
            self.status = "Select a completed export first.".into();
            return;
        };
        if self.busy {
            return;
        }
        let tools = self.tools.clone();
        let dir = self.image_dir.path().to_owned();
        let frame = self.frame;
        self.requested_frame = frame;
        let fps = self.fps;
        self.task(move |tx, _| {
            let (rate, total) = services::compare_info(&target)?;
            let t = frame as f64 / if fps > 0. { fps } else { rate };
            let (a, b) =
                services::frame_pair(&tools, &job.source, &target, job.preview_start + t, t, &dir)?;
            let _ = tx.send(Event::CompareInfo(rate, total));
            let _ = tx.send(Event::Frames(a, b));
            Ok("Comparison frame loaded.".into())
        });
    }
    fn export(&mut self, preview: bool) {
        if self.busy || self.scanning || self.picking {
            return;
        }
        let jobs = if preview {
            self.selected_job().cloned().into_iter().collect::<Vec<_>>()
        } else {
            self.jobs
                .iter()
                .filter(|j| j.status != "Done")
                .cloned()
                .collect()
        };
        if jobs.is_empty() {
            self.status = "No pending videos.".into();
            return;
        }
        self.busy = true;
        self.progress = 0.;
        self.queue_step = None;
        self.encode_progress = None;
        self.progress_clock = Instant::now();
        self.cancel.store(false, Ordering::SeqCst);
        let (tools, options, cancel, tx) = (
            self.tools.clone(),
            self.options.clone(),
            self.cancel.clone(),
            self.tx.clone(),
        );
        self.status = "Exporting queue".into();
        services::queue(jobs, tools, options, preview, cancel, tx);
    }
    fn field(&mut self, field: &'static str, delta: i32) {
        let o = &mut self.options;
        o.auto_mask &= !Self::auto_flag(field);
        match field {
            "resolution" => {
                let dims = [(1920, 1080), (2560, 1440), (3840, 2160), (7680, 4320)];
                let i = dims
                    .iter()
                    .position(|d| *d == (o.width, o.height))
                    .unwrap_or(0) as i32;
                (o.width, o.height) = dims[(i + delta).rem_euclid(4) as usize];
            }
            "width" => o.width = (o.width as i32 + delta * 16).clamp(16, 16384) as u32,
            "height" => o.height = (o.height as i32 + delta * 16).clamp(16, 16384) as u32,
            "algorithm" => {
                let list = ["ngx-vsr", "lanczos", "npp_linear"];
                let i = list.iter().position(|s| *s == o.algorithm).unwrap_or(0) as i32;
                o.algorithm = list[(i + delta).rem_euclid(3) as usize].into();
            }
            "vsr" => o.quality = (o.quality as i32 + delta).clamp(1, 4) as u32,
            "strength" => o.strength = (o.strength + delta as f64 * 0.1).clamp(0., 1.),
            "cq" => {
                o.cq = (o.cq + delta as f64).clamp(0., if o.codec == "av1" { 63. } else { 51. })
            }
            "codec" => o.codec = if o.codec == "hevc" { "av1" } else { "hevc" }.into(),
            "depth" => o.depth = if o.depth == 10 { 8 } else { 10 },
            "preset" => {
                let n = o.preset.trim_start_matches('P').parse::<i32>().unwrap_or(4);
                o.preset = format!("P{}", (n - 1 + delta).rem_euclid(7) + 1);
            }
            "rate" => {
                o.auto_mask &= !core::AUTO_CQ;
                let list = ["quality", "vbr", "cbr"];
                let i = list.iter().position(|s| *s == o.rate_mode).unwrap_or(0) as i32;
                o.rate_mode = list[(i + delta).rem_euclid(3) as usize].into();
            }
            "bitrate" => o.bitrate = (o.bitrate as i32 + delta * 1000).clamp(1000, 200000) as u32,
            "maxrate" => o.maxrate = (o.maxrate as i32 + delta * 1000).clamp(0, 200000) as u32,
            "lookahead" => o.lookahead = (o.lookahead as i32 + delta).clamp(0, 32) as u32,
            "gop" => o.gop = (o.gop as i32 + delta * 10).clamp(0, 10000) as u32,
            "multipass" => {
                let list = ["none", "2pass-quarter", "2pass-full"];
                let i = list.iter().position(|s| *s == o.multipass).unwrap_or(0) as i32;
                o.multipass = list[(i + delta).rem_euclid(3) as usize].into();
            }
            "aq" => o.aq = !o.aq,
            "taq" => o.temporal_aq = !o.temporal_aq,
            "aspect" => o.aspect = if o.aspect == "fit" { "stretch" } else { "fit" }.into(),
            "hdr" => o.preserve = !o.preserve,
            "audio" => o.audio = if o.audio == "copy" { "aac" } else { "copy" }.into(),
            "audio_rate" => {
                o.audio_bitrate = (o.audio_bitrate as i32 + delta * 32).clamp(32, 1024) as u32
            }
            "subs" => o.subtitles = !o.subtitles,
            "chapters" => o.chapters = !o.chapters,
            "deint" => {
                let list = ["off", "auto", "tff", "bff"];
                let i = list.iter().position(|s| *s == o.deinterlace).unwrap_or(0) as i32;
                o.deinterlace = list[(i + delta).rem_euclid(4) as usize].into();
            }
            "denoise" => o.denoise = (o.denoise + delta as f64 * 0.5).clamp(0., 10.),
            "denoise_mode" => {
                o.denoise_mode = if o.denoise_mode == "high" { "fast" } else { "high" }.into()
            }
            "deband" => o.deband = (o.deband as i32 + delta).clamp(0, 31) as u32,
            "scene_threshold" => {
                o.scene_threshold = (o.scene_threshold + delta as f64).clamp(1., 100.)
            }
            "start" => o.start = (o.start + delta as f64 * 5.).clamp(0., 86400.),
            "length" => o.length = (o.length + delta as f64 * 5.).clamp(5., 120.),
            "clear_scenes" => {
                o.auto_mask &= !core::AUTO_SCENES;
                o.scenes.clear();
                o.scene_source = None;
            }
            _ => (),
        }
    }
    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((key, _, _)) = self.editing_dimension.as_ref() {
            let key = *key;
            self.finish_dimension(key);
        }
        match action {
            Action::Auto(key) => {
                let flag = if key == "all" {
                    core::AUTO_ALL
                } else {
                    Self::auto_flag(key)
                };
                if self.options.auto_mask & flag == flag {
                    self.options.auto_mask &= !flag;
                } else {
                    self.options.auto_mask |= flag;
                    if flag & (core::AUTO_CQ | core::AUTO_SCENES) != 0 {
                        self.options.rate_mode = "quality".into();
                    }
                }
                self.status = "Automatic quality settings updated.".into();
            }
            Action::Fallback if !self.busy => {
                self.options.algorithm = "lanczos".into();
                self.status = "Lanczos selected for testing.".into();
            }
            Action::Page(p) => {
                self.page = p;
                self.playing = false;
                if p == 5 {
                    self.refresh_gpu();
                }
                if p == 3 && !self.busy {
                    self.frame = 0;
                    self.loaded_frame = u64::MAX;
                    self.images = None;
                    self.load_frame();
                }
            }
            Action::Select(i) => {
                self.selected = Some(i);
                self.frame = 0;
                self.loaded_frame = u64::MAX;
                self.frames = 1;
                self.images = None;
            }
            Action::Move(i, d) if !self.busy => {
                let to = i as i32 + d;
                if to >= 0 && (to as usize) < self.jobs.len() {
                    self.jobs.swap(i, to as usize);
                    self.selected = Some(to as usize);
                }
            }
            Action::Remove(i) if !self.busy => {
                self.jobs.remove(i);
                self.selected = None;
                self.images = None;
            }
            Action::AddFiles if !self.busy => {
                self.open_picker(Picker::Videos);
            }
            Action::AddFolder if !self.busy => {
                self.open_picker(Picker::Folder);
            }
            Action::Output if !self.busy => {
                if let Some(i) = self.selected {
                    let job = &self.jobs[i];
                    let name = Path::new(&job.target)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    self.open_picker(Picker::Output(job.id.clone(), name));
                }
            }
            Action::Export(p) => self.export(p),
            Action::Cancel => {
                self.cancel.store(true, Ordering::SeqCst);
                self.playing = false;
                self.status = "Cancelling…".into();
            }
            Action::Copy => {
                if let Some(j) = self.selected_job() {
                    let options = services::resolve_options(self.options.clone(), &j.info);
                    match crate::core::args(&j.source, &j.target, &options) {
                        Ok(a) => {
                            let cmd = std::iter::once(self.tools.nvencc.clone())
                                .chain(a)
                                .map(|s| crate::core::quote(&s))
                                .collect::<Vec<_>>()
                                .join(" ");
                            cx.write_to_clipboard(ClipboardItem::new_string(cmd));
                            self.status = "Command copied.".into();
                        }
                        Err(e) => self.status = e,
                    }
                }
            }
            Action::Field(f, d) => self.field(f, d),
            Action::Profile(p) => {
                self.options.auto_mask = 0;
                let (strength, cq, preset, look) = [
                    (0.7, 18., "P6", 16),
                    (1., 16., "P7", 24),
                    (0.4, 18., "P6", 16),
                    (0.7, 21., "P4", 0),
                ][p];
                self.options.strength = strength;
                self.options.cq = cq;
                self.options.preset = preset.into();
                self.options.lookahead = look;
                self.options.aq = p != 3;
                self.options.algorithm = "ngx-vsr".into();
                self.options.quality = 4;
                self.options.rate_mode = "quality".into();
                self.options.maxrate = 0;
                self.options.denoise = 0.;
                self.options.deband = 0;
                self.status = "Quality profile applied.".into();
            }
            Action::Theme => {
                self.theme = (self.theme + 1) % 4;
                let _ = services::write_json("gpui-theme.json", &self.theme);
            }
            Action::Tool(kind) if !self.busy => {
                self.open_picker(Picker::Tool(kind));
            }
            Action::Download => {
                let tools = self.tools.clone();
                self.status = "Downloading NVEncC and FFmpeg…".into();
                self.task(move |tx, c| {
                    services::install_tools(tools, true, true, &c, &tx)?;
                    Ok("Tools installed.".into())
                });
            }
            Action::CheckGpu => self.refresh_gpu(),
            Action::Scan => {
                self.options.auto_mask &= !core::AUTO_SCENES;
                if let Some(j) = self.selected_job().cloned() {
                    self.scene_source = j.source.clone();
                    let tools = self.tools.clone();
                    let q = self.options.cq;
                    let threshold = self.options.scene_threshold;
                    self.status = "Detecting scenes…".into();
                    self.task(move |tx, c| {
                        let scan = services::scenes(&tools, &j.source, threshold, q, "Detecting scenes", &tx, &c)?;
                        let message = if scan.detected > scan.zones.len() {
                            format!(
                                "Detected {} scenes, grouped into {} editable quality zones.",
                                scan.detected,
                                scan.zones.len()
                            )
                        } else {
                            format!("Scene detection complete. {} zones.", scan.zones.len())
                        };
                        let _ = tx.send(Event::Scenes(scan.zones));
                        Ok(message)
                    });
                }
            }
            Action::Scene(i, d) => {
                self.options.auto_mask &= !core::AUTO_SCENES;
                if let Some(z) = self.options.scenes.get_mut(i) {
                    z.quality = (z.quality + d as f64).clamp(
                        0.,
                        if self.options.codec == "av1" {
                            63.
                        } else {
                            51.
                        },
                    );
                }
            }
            Action::Metrics => {
                if let Some(j) = self.selected_job().cloned() {
                    if let Some(target) = j.result {
                        let tools = self.tools.clone();
                        self.status = "Measuring quality…".into();
                        self.task(move |tx, _| {
                            let m = services::metrics(&tools, &j.source, &target, j.preview_start)?;
                            let _ = tx.send(Event::Metrics(m));
                            Ok("Metrics complete.".into())
                        });
                    }
                }
            }
            Action::Frame(d) if !self.busy => {
                self.playing = false;
                self.frame = (self.frame as i64 + d as i64)
                    .clamp(0, self.frames.saturating_sub(1) as i64)
                    as u64;
                self.load_frame();
            }
            Action::Play => {
                self.playing = !self.playing;
                self.last_play = Instant::now();
            }
            Action::Zoom => self.zoom = (self.zoom + 1) % 3,
            Action::Fullscreen => window.toggle_fullscreen(),
            Action::Merge(normalize) if !self.busy => {
                if self
                    .jobs
                    .iter()
                    .filter(|j| j.status == "Done" && j.result.is_some())
                    .count()
                    < 2
                {
                    self.status = "Complete two full exports first.".into();
                } else {
                    self.open_picker(Picker::Merge(normalize));
                }
            }
            Action::Benchmark => {
                if let Some(j) = self.selected_job().cloned() {
                    let tools = self.tools.clone();
                    let opts = self.options.clone();
                    self.status = "Benchmarking VSR levels…".into();
                    self.task(move |tx, c| {
                        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
                        let mut results = vec![];
                        for q in 1..=4 {
                            let mut o = opts.clone();
                            o.quality = q;
                            o.algorithm = "ngx-vsr".into();
                            o.start = 0.;
                            o.length = 10.;
                            let mut job = Job::new(j.source.clone());
                            job.target =
                                dir.path().join("bench.mkv").to_string_lossy().into_owned();
                            let start = Instant::now();
                            let out = services::encode(job, &tools, o, true, &c, &tx)?;
                            let elapsed = start.elapsed().as_secs_f64();
                            let file = out.result.unwrap();
                            let (fps, n) =
                                services::compare_info(&file).unwrap_or((24., 0));
                            results.push(format!(
                                "VSR {q}  ·  {:.1} fps  ·  {elapsed:.1}s",
                                n as f64 / elapsed.max(0.001)
                            ));
                            let _ = fps;
                            let _ = std::fs::remove_file(file);
                        }
                        let _ = tx.send(Event::Benchmark(results));
                        Ok("Benchmark complete.".into())
                    });
                }
            }
            Action::SavePreset => self.open_picker(Picker::SavePreset),
            Action::ImportPreset => self.open_picker(Picker::ImportPreset),
            Action::ApplyPreset(i) => {
                self.options = self.presets[i].options.clone();
                self.page = 1;
                self.status = "Preset applied.".into();
            }
            Action::ContentPreset(key) => {
                let label = core::apply_content_preset(&mut self.options, key);
                if !label.is_empty() {
                    self.status = format!("{label} preset applied.");
                }
            }
            Action::DeletePreset(i) => {
                self.presets.remove(i);
                let _ = services::write_json("gpui-presets.json", &self.presets);
            }
            Action::ExportPreset(i) => {
                self.open_picker(Picker::ExportPreset(self.presets[i].clone()))
            }
            Action::History => {
                self.history = services::read_json("gpui-history.json").unwrap_or_default();
            }
            Action::Retry(i) if !self.busy => {
                let h = self.history[i].clone();
                let mut j = Job::new(h.source);
                j.target = h
                    .target
                    .replace(".mkv", &format!("_retry_{}.mkv", uuid::Uuid::new_v4()));
                self.jobs.push(j);
                self.selected = Some(self.jobs.len() - 1);
                self.options = h.options;
                self.page = 0;
            }
            Action::ClearLog => self.log.clear(),
            Action::Info(key) => {
                self.info_open = if self.info_open == Some(key) { None } else { Some(key) };
            }
            _ => (),
        }
        cx.notify();
    }
}

impl Studio {
    fn light(&self) -> bool {
        THEMES[self.theme].light
    }
    fn fg(&self) -> u32 {
        THEMES[self.theme].fg
    }
    fn muted(&self) -> u32 {
        THEMES[self.theme].muted
    }
    fn on_accent(&self) -> u32 {
        THEMES[self.theme].on_accent
    }
    fn accent(&self) -> u32 {
        THEMES[self.theme].accent
    }
    fn panel(&self) -> u32 {
        THEMES[self.theme].panel
    }
    fn surface(&self) -> gpui::Rgba {
        alpha(self.panel(), if self.light() { 0.55 } else { 0.38 })
    }
    fn chrome(&self) -> gpui::Rgba {
        alpha(self.panel(), if self.light() { 0.55 } else { 0.40 })
    }
    fn raised(&self) -> gpui::Rgba {
        alpha(0xffffff, if self.light() { 0.52 } else { 0.10 })
    }
    fn row_surface(&self) -> gpui::Rgba {
        alpha(0xffffff, if self.light() { 0.38 } else { 0.055 })
    }
    fn glass_edge(&self) -> gpui::Rgba {
        alpha(0xffffff, if self.light() { 0.75 } else { 0.16 })
    }
    fn faint_edge(&self) -> gpui::Rgba {
        alpha(0xffffff, if self.light() { 0.55 } else { 0.09 })
    }
    fn glass_shadow(&self) -> Vec<gpui::BoxShadow> {
        if self.light() {
            vec![
                gpui::BoxShadow::new(px(0.), px(10.), alpha(0x1b3a6b, 0.16).into())
                    .blur_radius(px(26.))
                    .spread_radius(px(-8.)),
            ]
        } else {
            vec![
                gpui::BoxShadow::new(px(0.), px(14.), alpha(0x020617, 0.40).into())
                    .blur_radius(px(30.))
                    .spread_radius(px(-8.)),
            ]
        }
    }
    fn glow(
        &self,
        color: u32,
        a: f32,
        size: f32,
        right: Option<f32>,
        left: Option<f32>,
        top: f32,
        angle: f32,
    ) -> gpui::Div {
        let mut g = div()
            .absolute()
            .top(px(top))
            .w(px(size))
            .h(px(size))
            .bg(gpui::linear_gradient(
                angle,
                gpui::linear_color_stop(alpha(color, a), 0.0),
                gpui::linear_color_stop(alpha(color, 0.0), 0.5),
            ));
        if let Some(r) = right {
            g = g.right(px(r));
        }
        if let Some(l) = left {
            g = g.left(px(l));
        }
        g
    }
    fn card(&self) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .rounded_xl()
            .bg(self.surface())
            .border_1()
            .border_color(self.glass_edge())
            .shadow(self.glass_shadow())
    }
    fn pill(&self, label: impl Into<String>, tone: u32) -> gpui::Div {
        div()
            .px_2()
            .py_1()
            .rounded_full()
            .bg(self.raised())
            .border_1()
            .border_color(self.glass_edge())
            .text_xs()
            .text_color(rgb(tone))
            .child(label.into())
    }
    fn button(
        &self,
        id: impl Into<String>,
        label: impl Into<String>,
        action: Action,
        active: bool,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let accent = self.accent();
        let on_accent = self.on_accent();
        let fg = self.fg();
        let mut b = div()
            .id(SharedString::from(id.into()))
            .flex_none()
            .px_3()
            .py_2()
            .rounded_lg()
            .text_sm()
            .border_1()
            .bg(if active { alpha(accent, 1.) } else { self.raised() })
            .border_color(if active {
                alpha(0xffffff, 0.35)
            } else {
                self.glass_edge()
            })
            .text_color(rgb(if active { on_accent } else { fg }))
            .child(label.into());
        if active {
            b = b.shadow(vec![
                gpui::BoxShadow::new(px(0.), px(6.), alpha(accent, 0.42).into())
                    .blur_radius(px(18.))
                    .spread_radius(px(-4.)),
            ]);
        }
        if enabled {
            b.cursor_pointer()
                .hover(move |s| {
                    s.bg(alpha(accent, if active { 0.85 } else { 0.30 }))
                        .text_color(rgb(if active { on_accent } else { fg }))
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
                )
                .into_any_element()
        } else {
            b.opacity(0.4).into_any_element()
        }
    }
    fn heading(&self, title: &str, subtitle: &str) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pb_1()
            .child(
                div()
                    .text_xl()
                    .text_color(rgb(self.fg()))
                    .child(title.to_string()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(self.muted()))
                    .child(subtitle.to_string()),
            )
    }
    fn section_header(&self, title: &str, hint: &str) -> impl IntoElement {
        let mut head = div()
            .flex()
            .flex_col()
            .gap_1()
            .pt_3()
            .px_1()
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(self.accent()))
                    .child(title.to_uppercase()),
            );
        if !hint.is_empty() {
            head = head.child(
                div()
                    .text_xs()
                    .text_color(rgb(self.muted()))
                    .child(hint.to_string()),
            );
        }
        head
    }
    fn nav_item(
        &self,
        i: usize,
        badge: Option<String>,
        warn: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active = self.page == i;
        let accent = self.accent();
        let fg = self.fg();
        let muted = self.muted();
        let hover_bg = alpha(0xffffff, if self.light() { 0.35 } else { 0.08 });
        let active_bg = alpha(0xffffff, if self.light() { 0.60 } else { 0.14 });
        let mut item = div()
            .id(format!("nav-{i}"))
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .px_2()
            .py_2()
            .rounded_lg()
            .cursor_pointer()
            .text_sm()
            .border_1()
            .bg(if active {
                active_bg
            } else {
                alpha(0xffffff, 0.0)
            })
            .border_color(if active {
                self.glass_edge()
            } else {
                alpha(0xffffff, 0.0)
            })
            .text_color(rgb(if active { accent } else { fg }))
            .hover(move |s| s.bg(hover_bg).text_color(rgb(accent)))
            .on_click(
                cx.listener(move |this, _, window, cx| this.act(Action::Page(i), window, cx)),
            )
            .child(
                div()
                    .w(px(3.))
                    .h(px(16.))
                    .rounded_full()
                    .bg(if active {
                        alpha(accent, 1.)
                    } else {
                        alpha(accent, 0.)
                    }),
            )
            .child(div().flex_1().min_w_0().child(PAGES[i]));
        if let Some(label) = badge {
            item = item.child(
                div()
                    .px_2()
                    .rounded_full()
                    .text_xs()
                    .bg(self.raised())
                    .text_color(rgb(if warn { accent } else { muted }))
                    .child(label),
            );
        }
        if active {
            item.with_animation(
                format!("nav-active-{i}"),
                Animation::new(Duration::from_millis(240)).with_easing(gpui::ease_out_quint()),
                |el, d| el.opacity(0.45 + 0.55 * d.clamp(0., 1.)),
            )
            .into_any_element()
        } else {
            item.into_any_element()
        }
    }
    fn field_row(
        &self,
        key: &'static str,
        label: &str,
        value: String,
        help: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let accent = self.accent();
        let on_accent = self.on_accent();
        let muted = self.muted();
        let flag = Self::auto_flag(key);
        let automatic = flag != 0 && self.options.auto_mask & flag != 0;
        let mut row = div()
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(self.row_surface())
            .border_1()
            .border_color(self.faint_edge())
            .child({
                let open = self.info_open == Some(key);
                let icon = div()
                    .id(format!("{key}-info"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .w(px(18.))
                    .h(px(18.))
                    .rounded_full()
                    .text_xs()
                    .cursor_pointer()
                    .bg(if open { alpha(accent, 1.) } else { self.raised() })
                    .text_color(rgb(if open { on_accent } else { muted }))
                    .child("i")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.act(Action::Info(key), window, cx);
                    }));
                let mut info = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(self.fg()))
                                    .child(label.to_string()),
                            )
                            .child(icon),
                    );
                if open {
                    info = info.child(
                        div()
                            .text_xs()
                            .text_color(rgb(accent))
                            .child(help.to_string()),
                    );
                }
                info
            });
        if self.slider_spec(key).is_some() {
            row = row.child(self.slider(key, value, automatic, cx));
        } else {
            row = row
                .child(self.button(
                    format!("{key}-minus"),
                    "−",
                    Action::Field(key, -1),
                    false,
                    true,
                    cx,
                ))
                .child(
                    div()
                        .min_w(px(88.))
                        .text_center()
                        .text_sm()
                        .text_color(rgb(accent))
                        .child(if automatic { "Auto".to_string() } else { value }),
                )
                .child(self.button(
                    format!("{key}-plus"),
                    "+",
                    Action::Field(key, 1),
                    false,
                    true,
                    cx,
                ));
        }
        if flag != 0 {
            row.child(self.button(
                format!("{key}-auto"),
                "Auto",
                Action::Auto(key),
                automatic,
                true,
                cx,
            ))
        } else {
            row
        }
    }
    fn queue_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let muted = self.muted();
        let fg = self.fg();
        let total = self.jobs.len();
        let done = self.jobs.iter().filter(|j| j.result.is_some()).count();
        let pending = total - done;
        let summary = if total == 0 {
            "No videos yet".to_string()
        } else {
            format!("{total} videos  ·  {done} done  ·  {pending} to export")
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Queue",
                "Add videos, pick one to check, then export all pending files.",
            ));
        let mut toolbar = self.card().child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .px_3()
                .py_3()
                .child(self.button("add", "Add videos", Action::AddFiles, true, !self.busy, cx))
                .child(self.button("folder", "Add folder", Action::AddFolder, false, !self.busy, cx))
                .child(self.button(
                    "output",
                    "Output path",
                    Action::Output,
                    false,
                    !self.busy && self.selected.is_some(),
                    cx,
                ))
                .child(self.button(
                    "copy",
                    "Copy command",
                    Action::Copy,
                    false,
                    self.selected.is_some(),
                    cx,
                ))
                .child(div().flex_1())
                .child(div().text_xs().text_color(rgb(muted)).child(summary)),
        );
        let pending_times: Vec<f64> = self
            .jobs
            .iter()
            .filter(|j| j.result.is_none())
            .filter_map(|j| services::estimate_seconds(&self.options, &j.info))
            .collect();
        if !pending_times.is_empty() {
            let pending_count = self.jobs.iter().filter(|j| j.result.is_none()).count();
            let total_time: f64 = pending_times.iter().sum();
            let partial = if pending_times.len() < pending_count {
                " (some videos have no estimate yet)"
            } else {
                ""
            };
            toolbar = toolbar.child(
                div().px_3().pb_3().text_xs().text_color(rgb(accent)).child(format!(
                    "Estimated export time for queued videos: {}{partial}",
                    services::format_duration(total_time)
                )),
            );
        }
        body = body.child(toolbar);
        if self.jobs.is_empty() {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .w_full()
                    .p_8()
                    .rounded_xl()
                    .bg(self.surface())
                    .border_1()
                    .border_dashed()
                    .border_color(self.glass_edge())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(44.))
                            .h(px(44.))
                            .rounded_full()
                            .bg(alpha(accent, 0.20))
                            .border_1()
                            .border_color(alpha(accent, 0.55))
                            .text_lg()
                            .text_color(rgb(accent))
                            .child("+"),
                    )
                    .child(div().text_sm().text_color(rgb(fg)).child("Drop videos or folders here"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(muted))
                            .child("MP4, MKV, MOV and WebM files are supported."),
                    )
                    .child(self.button("add-empty", "Add videos", Action::AddFiles, true, !self.busy, cx)),
            );
        }
        for (i, j) in self.jobs.iter().enumerate() {
            let selected = self.selected == Some(i);
            let estimate = if j.result.is_none() {
                services::estimate_seconds(&self.options, &j.info)
                    .map(|s| format!("Estimated time  ·  {}", services::format_duration(s)))
            } else {
                None
            };
            let name = Path::new(&j.source)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let finished = j.result.is_some();
            let running = j.status == "Encoding" || j.status == "Previewing";
            let status_tone = if finished || running { accent } else { muted };
            let status_text = if j.status.starts_with("Done: ") {
                "Done".to_string()
            } else {
                j.status.clone()
            };
            let meta = if j.metadata.is_empty() {
                j.source.clone()
            } else {
                j.metadata.clone()
            };
            let row = div()
                    .id(format!("job-{i}"))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_3()
                    .rounded_xl()
                    .bg(if selected {
                        alpha(accent, 0.16)
                    } else {
                        self.surface()
                    })
                    .border_1()
                    .border_color(if selected {
                        alpha(accent, 0.75)
                    } else {
                        self.glass_edge()
                    })
                    .shadow(if selected {
                        vec![
                            gpui::BoxShadow::new(px(0.), px(10.), alpha(accent, 0.22).into())
                                .blur_radius(px(24.)),
                        ]
                    } else {
                        Vec::new()
                    })
                    .child(
                        div()
                            .id(format!("select-{i}"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .w(px(32.))
                            .h(px(32.))
                            .rounded_lg()
                            .bg(if selected { alpha(accent, 1.) } else { self.raised() })
                            .border_1()
                            .border_color(if selected {
                                alpha(0xffffff, 0.35)
                            } else {
                                self.glass_edge()
                            })
                            .text_color(rgb(if selected { self.on_accent() } else { fg }))
                            .text_xs()
                            .cursor_pointer()
                            .child(format!("{:02}", i + 1))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.act(Action::Select(i), window, cx)
                            })),
                    )
                    .child(
                        div()
                            .id(format!("pick-{i}"))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .cursor_pointer()
                            .child(div().text_sm().text_color(rgb(fg)).child(name))
                            .child(div().text_xs().text_color(rgb(muted)).child(meta))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(format!("→ {}", j.target)),
                            )
                            .children(estimate.map(|text| {
                                div().text_xs().text_color(rgb(accent)).child(text)
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.act(Action::Select(i), window, cx)
                            })),
                    )
                    .child(self.pill(status_text.clone(), status_tone).with_animation(
                        format!("job-status-{}-{}", j.id, status_text),
                        Animation::new(Duration::from_millis(260)).with_easing(gpui::ease_in_out),
                        |el, d| el.opacity(0.35 + 0.65 * d.clamp(0., 1.)),
                    ))
                    .child(self.button(
                        format!("up-{i}"),
                        "↑",
                        Action::Move(i, -1),
                        false,
                        !self.busy && i > 0,
                        cx,
                    ))
                    .child(self.button(
                        format!("down-{i}"),
                        "↓",
                        Action::Move(i, 1),
                        false,
                        !self.busy && i + 1 < self.jobs.len(),
                        cx,
                    ))
                    .child(self.button(
                        format!("remove-{i}"),
                        "×",
                        Action::Remove(i),
                        false,
                        !self.busy,
                        cx,
                    ));
            body = body.child(row.with_animation(
                format!("job-in-{}", j.id),
                Animation::new(Duration::from_millis(300)).with_easing(gpui::ease_out_quint()),
                |el, d| {
                    let d = d.clamp(0., 1.);
                    el.opacity(0.25 + 0.75 * d).top(px((1. - d) * 10.))
                },
            ));
        }
        let selected_name = self
            .selected_job()
            .map(|j| {
                Path::new(&j.source)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| "Select a video in the list".into());
        body.child(
            self.card().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(muted)).child("SELECTED VIDEO"))
                            .child(div().text_sm().text_color(rgb(fg)).child(selected_name)),
                    )
                    .child(self.button(
                        "preview",
                        "Preview clip",
                        Action::Export(true),
                        false,
                        !self.busy && self.selected.is_some(),
                        cx,
                    ))
                    .child(self.button(
                        "compare",
                        "Compare frames",
                        Action::Page(3),
                        false,
                        self.selected_job().is_some_and(|j| j.result.is_some()),
                        cx,
                    ))
                    .child(self.button("combine", "Combine", Action::Page(4), false, true, cx)),
            ),
        )
    }
    fn export_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let o = &self.options;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.heading(
                "Export settings",
                "Set output size, encoder and streams. Changes apply to every video in the queue.",
            ))
            .child(self.section_header(
                "Quality profiles",
                "Quick starting points. Fine-tune below, or save your own in Presets.",
            ))
            .child(
                self.card().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .children(
                            ["Natural", "Maximum detail", "Gentle VSR", "Faster preview"]
                                .into_iter()
                                .enumerate()
                                .map(|(i, s)| {
                                    self.button(
                                        format!("profile-{i}"),
                                        s,
                                        Action::Profile(i),
                                        false,
                                        true,
                                        cx,
                                    )
                                }),
                        )
                        .child(self.button(
                            "auto-export-quality",
                            "Auto all video quality",
                            Action::Auto("all"),
                            o.auto_mask == core::AUTO_ALL,
                            true,
                            cx,
                        )),
                ),
            )
            .child(self.section_header(
                "Output size",
                "Resolution and aspect ratio of the upscaled video.",
            ))
            .child(self.field_row(
                "resolution",
                "Resolution",
                format!("{} × {}", self.dimensions().0, self.dimensions().1),
                "Cycle through 1080p, 1440p, 4K and 8K.",
                cx,
            ))
            .child(self.dimension_row("width", 0, cx))
            .child(self.dimension_row("height", 1, cx))
            .child(self.field_row(
                "aspect",
                "Aspect ratio",
                o.aspect.clone(),
                "Fit preserves source proportions.",
                cx,
            ));
        body = body.child(self.section_header(
            "Super resolution",
            "RTX VSR uses the NVIDIA GPU. Lanczos and NPP linear are fallback filters.",
        ));
        body = body.child(self.field_row(
            "algorithm",
            "Resize filter",
            o.algorithm.clone(),
            "RTX VSR, Lanczos or NPP linear.",
            cx,
        ));
        if o.algorithm == "ngx-vsr" {
            body = body.child(self.field_row(
                "vsr",
                "VSR quality",
                o.quality.to_string(),
                "Quality level 1–4.",
                cx,
            ));
            body = body.child(self.field_row(
                "strength",
                "VSR strength",
                format!("{:.1}", o.strength),
                "Enhancement strength from 0 to 1.",
                cx,
            ));
        }
        body = body.child(self.section_header(
            "Encoding",
            "Codec, quality and speed. P1 is fastest, P7 gives the best quality.",
        ));
        body = body.child(self.field_row(
            "codec",
            "Codec",
            o.codec.clone(),
            "HEVC or AV1, depending on GPU support.",
            cx,
        ));
        body = body.child(self.field_row(
            "depth",
            "Bit depth",
            o.depth.to_string(),
            "8-bit or 10-bit output.",
            cx,
        ));
        body = body.child(self.field_row(
            "rate",
            "Rate control",
            o.rate_mode.clone(),
            "Quality VBR, bitrate VBR or CBR.",
            cx,
        ));
        if o.rate_mode == "quality" {
            body = body.child(self.field_row(
                "cq",
                "VBR quality",
                format!("{:.1}", o.cq),
                "Lower values generally preserve more detail.",
                cx,
            ));
        } else {
            body = body.child(self.field_row(
                "bitrate",
                "Bitrate",
                format!("{} kb/s", o.bitrate),
                "Used for bitrate VBR and CBR.",
                cx,
            ));
        }
        if o.rate_mode != "cbr" {
            body = body.child(self.field_row(
                "maxrate",
                "Maximum bitrate",
                format!("{} kb/s", o.maxrate),
                "Zero uses the encoder default.",
                cx,
            ));
        }
        body = body.child(self.field_row(
            "preset",
            "Encoder preset",
            o.preset.clone(),
            "P1 favors speed, P7 favors quality.",
            cx,
        ));
        body = body.child(self.field_row(
            "lookahead",
            "Lookahead",
            o.lookahead.to_string(),
            "Number of future frames.",
            cx,
        ));
        body = body.child(self.field_row(
            "gop",
            "GOP length",
            o.gop.to_string(),
            "Zero uses the encoder default.",
            cx,
        ));
        body = body.child(self.field_row(
            "multipass",
            "Multipass",
            o.multipass.clone(),
            "Choose encoder multipass analysis.",
            cx,
        ));
        body = body.child(self.field_row(
            "aq",
            "Spatial AQ",
            o.aq.to_string(),
            "Adaptive quantization within frames.",
            cx,
        ));
        body = body.child(self.field_row(
            "taq",
            "Temporal AQ",
            o.temporal_aq.to_string(),
            "Adaptive quantization across frames.",
            cx,
        ));
        body = body.child(self.section_header(
            "Audio and streams",
            "Audio, color metadata, subtitles and chapters.",
        ));
        body = body.child(self.field_row(
            "audio",
            "Audio",
            o.audio.clone(),
            "Copy or encode AAC.",
            cx,
        ));
        if o.audio == "aac" {
            body = body.child(self.field_row(
                "audio_rate",
                "Audio bitrate",
                format!("{} kb/s", o.audio_bitrate),
                "AAC bitrate per track.",
                cx,
            ));
        }
        body = body.child(self.field_row(
            "hdr",
            "Color metadata",
            o.preserve.to_string(),
            "Preserve source color and static HDR tags.",
            cx,
        ));
        body = body.child(self.field_row(
            "subs",
            "Subtitles",
            o.subtitles.to_string(),
            "Copy compatible subtitle tracks.",
            cx,
        ));
        body = body.child(self.field_row(
            "chapters",
            "Chapters",
            o.chapters.to_string(),
            "Copy source chapters.",
            cx,
        ));
        body = body.child(self.section_header(
            "Preview clip",
            "Range used by Preview clip on the Queue page.",
        ));
        body = body.child(self.field_row(
            "start",
            "Preview start",
            format!("{:.0}s", o.start),
            "Seek position for preview clips.",
            cx,
        ));
        body = body.child(self.field_row(
            "length",
            "Preview length",
            format!("{:.0}s", o.length),
            "Duration of preview clips.",
            cx,
        ));
        body.child(
            div()
                .pt_2()
                .text_xs()
                .text_color(rgb(self.muted()))
                .child("Existing files are never overwritten. If the output name is taken, a numbered name such as clip (2).mp4 is used instead."),
        )
    }
    fn quality_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let o = &self.options;
        let accent = self.accent();
        let muted = self.muted();
        let fg = self.fg();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.heading(
                "Video quality",
                "Clean up noise and banding, then tune quality per scene.",
            ))
            .child(self.section_header(
                "Automatic quality",
                "Auto uses source metadata and conservative bitrate estimates.",
            ))
            .child(
                self.card().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .p_3()
                        .child(self.button(
                            "auto-quality",
                            "Auto all video quality",
                            Action::Auto("all"),
                            o.auto_mask == core::AUTO_ALL,
                            true,
                            cx,
                        ))
                        .child(self.button(
                            "auto-scenes",
                            "Auto scene quality",
                            Action::Auto("scenes"),
                            o.auto_mask & core::AUTO_SCENES != 0,
                            true,
                            cx,
                        ))
                        .child(div().flex_1().text_xs().text_color(rgb(muted)).child(
                            "Auto scene quality scans each full export and requires FFmpeg.",
                        )),
                ),
            )
            .child(self.section_header("Cleanup", "Optional filters applied before encoding."))
            .child(self.field_row(
                "deint",
                "Deinterlace",
                o.deinterlace.clone(),
                "Automatic uses interlaced flags. TFF and BFF force field order.",
                cx,
            ))
            .child(self.field_row(
                "denoise",
                "Noise reduction",
                format!("{:.1}", o.denoise),
                "HQDN3D spatial and temporal filtering.",
                cx,
            ));
        if o.denoise > 0. {
            body = body.child(self.field_row(
                "denoise_mode",
                "Noise reduction quality",
                if o.denoise_mode == "high" {
                    "High (NLMeans)"
                } else {
                    "Fast (HQDN3D)"
                }
                .to_string(),
                "Fast uses HQDN3D. High uses NLMeans for cleaner detail but is slower. Used only when noise reduction is above 0.",
                cx,
            ));
        }
        body = body.child(self.field_row(
            "deband",
            "Debanding",
            o.deband.to_string(),
            "Higher thresholds can soften edges.",
            cx,
        ));
        body = body.child(self.section_header(
            "Scene quality",
            "Higher threshold values detect fewer cuts. Closely spaced cuts are grouped when needed.",
        ));
        body = body.child(self.field_row(
            "scene_threshold",
            "Scene detection threshold",
            format!("{:.0}", o.scene_threshold),
            "Higher values detect fewer cuts. Closely spaced cuts are grouped when needed.",
            cx,
        ));
        body = body.child(
            self.card().child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .child(self.button(
                        "scan",
                        "Detect scenes",
                        Action::Scan,
                        true,
                        !self.busy && self.selected.is_some(),
                        cx,
                    ))
                    .child(self.button(
                        "metrics",
                        "Measure SSIM / PSNR",
                        Action::Metrics,
                        false,
                        !self.busy && self.selected_job().is_some_and(|j| j.result.is_some()),
                        cx,
                    ))
                    .child(self.button(
                        "clear-zones",
                        "Clear zones",
                        Action::Field("clear_scenes", 0),
                        false,
                        !o.scenes.is_empty(),
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(muted))
                            .child(format!("{} zones", o.scenes.len())),
                    ),
            ),
        );
        if !self.metrics.is_empty() {
            body = body.child(self.card().child(
                div().p_3().text_sm().text_color(rgb(accent)).child(self.metrics.clone()),
            ));
        }
        if o.scenes.is_empty() {
            body = body.child(
                div()
                    .px_1()
                    .text_xs()
                    .text_color(rgb(muted))
                    .child("No quality zones yet. Detect scenes to add them, or use Auto scene quality."),
            );
        }
        for (i, z) in o.scenes.iter().enumerate() {
            body = body.child(
                self.card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_2()
                        .child(
                            div()
                                .w(px(64.))
                                .text_xs()
                                .text_color(rgb(accent))
                                .child(format!("Scene {:02}", i + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .text_color(rgb(fg))
                                .child(format!("{:.2}s – {:.2}s", z.start, z.end)),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(accent))
                                .child(format!("CQ {:.0}", z.quality)),
                        )
                        .child(self.button(
                            format!("scene-minus-{i}"),
                            "−",
                            Action::Scene(i, -1),
                            false,
                            true,
                            cx,
                        ))
                        .child(self.button(
                            format!("scene-plus-{i}"),
                            "+",
                            Action::Scene(i, 1),
                            false,
                            true,
                            cx,
                        )),
                ),
            );
        }
        body.child(div().pt_2().px_1().text_xs().text_color(rgb(muted)).child(
            "Metrics compare the first 20 seconds against a Lanczos-scaled reference. Scene quality applies to the scanned source on full exports.",
        ))
    }
    fn timecode(seconds: f64) -> String {
        let tenths = (seconds.max(0.) * 10.).round() as u64;
        let whole = tenths / 10;
        let (h, m, s) = (whole / 3600, (whole / 60) % 60, whole % 60);
        if h > 0 {
            format!("{h}:{m:02}:{s:02}.{}", tenths % 10)
        } else {
            format!("{m}:{s:02}.{}", tenths % 10)
        }
    }
    fn compare_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rate = if self.fps > 0. { self.fps } else { 24. };
        let accent = self.accent();
        let muted = self.muted();
        let fg = self.fg();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Compare frames",
                "Check the source and the exported video at the same frame.",
            ))
            .child(
                self.card().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_3()
                        .child(self.button(
                            "load-frame",
                            "Load frame",
                            Action::Frame(0),
                            true,
                            !self.busy,
                            cx,
                        ))
                        .child(self.button(
                            "prev",
                            "← Frame",
                            Action::Frame(-1),
                            false,
                            !self.busy,
                            cx,
                        ))
                        .child(self.button(
                            "next",
                            "Frame →",
                            Action::Frame(1),
                            false,
                            !self.busy,
                            cx,
                        ))
                        .child(self.button(
                            "play",
                            if self.playing { "Pause" } else { "Play" },
                            Action::Play,
                            self.playing,
                            self.frames > 1,
                            cx,
                        ))
                        .child(self.button(
                            "zoom",
                            format!("Zoom {}%", [100, 150, 200][self.zoom]),
                            Action::Zoom,
                            false,
                            true,
                            cx,
                        ))
                        .child(self.button(
                            "fullscreen",
                            "Fullscreen",
                            Action::Fullscreen,
                            false,
                            true,
                            cx,
                        ))
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(muted))
                                .child(format!("Frame {} of {}", self.frame + 1, self.frames)),
                        ),
                ),
            );
        if let Some((a, b)) = &self.images {
            let h = px(320. * [1., 1.5, 2.][self.zoom]);
            let zoomed = self.zoom != 0;
            let time = Self::timecode(self.frame as f64 / rate);
            let panel = |label: &'static str, path: &str| {
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(label.to_uppercase()),
                            )
                            .child(div().text_xs().text_color(rgb(accent)).child(time.clone())),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(h)
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(self.glass_edge())
                            .bg(alpha(0x04070d, if self.light() { 0.82 } else { 0.60 }))
                            .child(
                                img(PathBuf::from(path))
                                    .size_full()
                                    .object_fit(if zoomed {
                                        ObjectFit::Cover
                                    } else {
                                        ObjectFit::Contain
                                    }),
                            ),
                    )
            };
            body = body.child(
                div()
                    .flex()
                    .gap_3()
                    .child(panel("Source", a))
                    .child(panel("Output", b))
                    .with_animation(
                        format!("compare-img-{}-{}", self.loaded_frame, self.zoom),
                        Animation::new(Duration::from_millis(180))
                            .with_easing(gpui::ease_out_quint()),
                        |el, d| el.opacity(0.25 + 0.75 * d.clamp(0., 1.)),
                    ),
            );
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .p_8()
                    .rounded_xl()
                    .bg(self.surface())
                    .border_1()
                    .border_dashed()
                    .border_color(self.glass_edge())
                    .child(div().text_sm().text_color(rgb(fg)).child("No frame loaded yet"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(muted))
                            .child("Export a video, select it in Queue, then open Compare frames."),
                    ),
            );
        }
        body.child(
            self.card()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_3()
                        .child(div().text_xs().text_color(rgb(muted)).child("POSITION"))
                        .child(self.slider_bar(
                            "compare",
                            Self::timecode(self.frame as f64 / rate),
                            false,
                            560.,
                            cx,
                        ))
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(muted))
                                .child(format!(
                                    "Total {}",
                                    Self::timecode(self.frames as f64 / rate)
                                )),
                        ),
                )
                .child(
                    div()
                        .px_3()
                        .pb_3()
                        .text_xs()
                        .text_color(rgb(muted))
                        .child(format!(
                            "Frame {} / {}  ·  {:.3} fps  ·  Zoom {}%  ·  {} long",
                            self.frame + 1,
                            self.frames,
                            self.fps,
                            [100, 150, 200][self.zoom],
                            Self::timecode(self.frames as f64 / rate)
                        )),
                ),
        )
    }
    fn merge_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let muted = self.muted();
        let fg = self.fg();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Combine",
                "Reorder the queue, then join completed full exports into one file. Original files are kept.",
            ));
        let completed = self
            .jobs
            .iter()
            .filter(|j| j.status == "Done" && j.result.is_some())
            .count();
        if self.jobs.is_empty() {
            body = body.child(
                div()
                    .p_8()
                    .rounded_xl()
                    .bg(self.surface())
                    .border_1()
                    .border_dashed()
                    .border_color(self.glass_edge())
                    .text_sm()
                    .text_color(rgb(muted))
                    .child("Add and export videos first. Completed exports appear here."),
            );
        } else {
            for (i, j) in self.jobs.iter().enumerate() {
                body = body.child(
                    self.card().child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_3()
                            .py_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_none()
                                    .w(px(32.))
                                    .h(px(32.))
                                    .rounded_lg()
                                    .bg(self.raised())
                                    .border_1()
                                    .border_color(self.glass_edge())
                                    .text_xs()
                                    .text_color(rgb(accent))
                                    .child(format!("{:02}", i + 1)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div().text_sm().text_color(rgb(fg)).child(
                                            Path::new(&j.source)
                                                .file_name()
                                                .unwrap_or_default()
                                                .to_string_lossy()
                                                .into_owned(),
                                        ),
                                    )
                                    .child(div().text_xs().text_color(rgb(muted)).child(
                                        if j.result.is_some() {
                                            format!("Export ready  ·  {}", j.target)
                                        } else {
                                            j.status.clone()
                                        },
                                    )),
                            )
                            .child(self.button(
                                format!("merge-up-{i}"),
                                "↑",
                                Action::Move(i, -1),
                                false,
                                !self.busy && i > 0,
                                cx,
                            ))
                            .child(self.button(
                                format!("merge-down-{i}"),
                                "↓",
                                Action::Move(i, 1),
                                false,
                                !self.busy && i + 1 < self.jobs.len(),
                                cx,
                            )),
                    ),
                );
            }
            body = body.child(
                self.card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_3()
                        .child(self.button(
                            "merge-copy",
                            "Combine · stream copy",
                            Action::Merge(false),
                            true,
                            !self.busy,
                            cx,
                        ))
                        .child(self.button(
                            "merge-normal",
                            "Combine · normalize SDR",
                            Action::Merge(true),
                            false,
                            !self.busy,
                            cx,
                        ))
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(muted))
                                .child(format!("{completed} ready to combine")),
                        ),
                ),
            );
        }
        body.child(div().px_1().text_xs().text_color(rgb(muted)).child(
            "Stream copy requires matching streams and is instant. SDR normalization re-encodes to the first export's size and frame rate, using the first audio track or silence.",
        ))
    }
    fn performance_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let muted = self.muted();
        let fg = self.fg();
        let benchmark_body: gpui::AnyElement = if self.benchmark.is_empty() {
            div()
                .px_3()
                .pb_3()
                .text_xs()
                .text_color(rgb(muted))
                .child("Select a video in Queue, then run the benchmark to test VSR levels 1–4 for 10 seconds each.")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .pb_3()
                .children(
                    self.benchmark
                        .iter()
                        .map(|s| div().text_sm().text_color(rgb(accent)).child(s.clone())),
                )
                .into_any_element()
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Performance",
                "GPU status, VSR benchmark, export history and process log.",
            ))
            .child(
                self.card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .pt_3()
                            .pb_2()
                            .child(div().flex_1().text_sm().text_color(rgb(fg)).child("GPU status"))
                            .child(self.button(
                                "gpu-refresh",
                                "Refresh GPU",
                                Action::CheckGpu,
                                false,
                                true,
                                cx,
                            )),
                    )
                    .child(div().px_3().pb_3().text_sm().text_color(rgb(muted)).child(
                        if self.gpu.is_empty() {
                            "Checking GPU status…".to_string()
                        } else {
                            self.gpu.clone()
                        },
                    )),
            )
            .child(
                self.card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .pt_3()
                            .pb_2()
                            .child(div().flex_1().text_sm().text_color(rgb(fg)).child("VSR benchmark"))
                            .child(self.button(
                                "benchmark",
                                "Benchmark VSR levels",
                                Action::Benchmark,
                                true,
                                !self.busy && self.selected.is_some(),
                                cx,
                            )),
                    )
                    .child(benchmark_body),
            )
            .child(self.section_header(
                "Export history",
                "Requeue a previous export with its saved settings.",
            ))
            .child(
                self.card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(rgb(muted))
                                .child(format!("{} saved exports", self.history.len())),
                        )
                        .child(self.button(
                            "history-refresh",
                            "Refresh history",
                            Action::History,
                            false,
                            true,
                            cx,
                        )),
                ),
            );
        if self.history.is_empty() {
            body = body.child(div().px_1().text_xs().text_color(rgb(muted)).child("No exports yet."));
        }
        for (i, h) in self.history.iter().enumerate().take(20) {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(self.row_surface())
                    .border_1()
                    .border_color(self.faint_edge())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().text_color(rgb(fg)).child(
                                Path::new(&h.target)
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                            ))
                            .child(div().text_xs().text_color(rgb(muted)).child(h.status.clone())),
                    )
                    .child(self.button(
                        format!("retry-{i}"),
                        "Requeue",
                        Action::Retry(i),
                        false,
                        !self.busy,
                        cx,
                    )),
            );
        }
        body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pt_2()
                .child(div().flex_1().text_sm().text_color(rgb(fg)).child("Process log"))
                .child(self.button("clear-log", "Clear", Action::ClearLog, false, true, cx)),
        )
        .child(
            div()
                .p_3()
                .rounded_xl()
                .border_1()
                .border_color(self.glass_edge())
                .bg(alpha(0x050c15, if self.light() { 0.85 } else { 0.72 }))
                .text_color(rgb(0xc7e6df))
                .text_xs()
                .child(if self.log.is_empty() {
                    "Process output will appear here.".into()
                } else {
                    self.log
                        .chars()
                        .rev()
                        .take(12000)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>()
                }),
        )
    }
    fn preset_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let muted = self.muted();
        let fg = self.fg();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Presets",
                "Starting points for common footage, and reusable settings saved as JSON.",
            ))
            .child(self.section_header(
                "Content presets",
                "Applies a group of settings for a kind of video.",
            ))
            .child(
                self.card()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .p_3()
                            .children(core::CONTENT_PRESETS.iter().map(|(key, label, _)| {
                                self.button(
                                    format!("content-{key}"),
                                    *label,
                                    Action::ContentPreset(key),
                                    false,
                                    true,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        div()
                            .px_3()
                            .pb_3()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(core::CONTENT_PRESETS.iter().map(|(_, label, hint)| {
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(format!("{label}: {hint}"))
                            })),
                    ),
            )
            .child(self.section_header(
                "Saved presets",
                "Save the current Export settings, or import and export JSON files.",
            ));
        if self.presets.is_empty() {
            body = body.child(
                div()
                    .px_1()
                    .text_xs()
                    .text_color(rgb(muted))
                    .child("No saved presets yet. Set up Export settings, then save them here."),
            );
        }
        for (i, p) in self.presets.iter().enumerate() {
            body = body.child(
                self.card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_2()
                        .child(div().flex_1().min_w_0().text_sm().text_color(rgb(fg)).child(p.name.clone()))
                        .child(self.button(
                            format!("apply-{i}"),
                            "Apply",
                            Action::ApplyPreset(i),
                            true,
                            true,
                            cx,
                        ))
                        .child(self.button(
                            format!("export-preset-{i}"),
                            "Export",
                            Action::ExportPreset(i),
                            false,
                            true,
                            cx,
                        ))
                        .child(self.button(
                            format!("delete-preset-{i}"),
                            "Delete",
                            Action::DeletePreset(i),
                            false,
                            true,
                            cx,
                        )),
                ),
            );
        }
        body.child(
            self.card().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_3()
                    .child(self.button(
                        "save-preset",
                        "Save current preset",
                        Action::SavePreset,
                        false,
                        true,
                        cx,
                    ))
                    .child(self.button(
                        "import-preset",
                        "Import JSON",
                        Action::ImportPreset,
                        false,
                        true,
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(accent))
                            .child("Presets are stored on this computer."),
                    ),
            ),
        )
    }
    fn tools_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = self.accent();
        let muted = self.muted();
        let fg = self.fg();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Tools",
                "Configure NVEncC and FFmpeg, or download them to Local AppData.",
            ));
        for (key, label, path) in [
            ("nvencc", "NVEncC", &self.tools.nvencc),
            ("ffmpeg", "FFmpeg", &self.tools.ffmpeg),
        ] {
            let found = !path.is_empty() && Path::new(path).is_file();
            body = body.child(
                self.card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_3()
                        .py_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(div().text_sm().text_color(rgb(fg)).child(label))
                                        .child(self.pill(
                                            if found { "Found" } else { "Not configured" },
                                            if found { accent } else { muted },
                                        )),
                                )
                                .child(div().text_xs().text_color(rgb(muted)).child(
                                    if path.is_empty() {
                                        "No path selected".to_string()
                                    } else {
                                        path.clone()
                                    },
                                )),
                        )
                        .child(self.button(
                            format!("browse-{key}"),
                            "Browse",
                            Action::Tool(key),
                            false,
                            !self.busy,
                            cx,
                        )),
                ),
            );
        }
        body = body
            .child(
                self.card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .pt_3()
                            .pb_2()
                            .child(div().flex_1().text_sm().text_color(rgb(fg)).child("Runtime checks"))
                            .child(self.button(
                                "refresh-checks",
                                "Run checks again",
                                Action::CheckGpu,
                                false,
                                true,
                                cx,
                            )),
                    )
                    .child(div().px_3().pb_3().text_sm().text_color(rgb(muted)).child(
                        if self.preflight.is_empty() {
                            "Running checks…".to_string()
                        } else {
                            self.preflight.clone()
                        },
                    )),
            )
            .child(
                self.card().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .py_3()
                        .child(self.button(
                            "download-tools",
                            "Download NVEncC + FFmpeg",
                            Action::Download,
                            true,
                            !self.busy,
                            cx,
                        ))
                        .child(self.button(
                            "fallback",
                            "Use Lanczos for testing",
                            Action::Fallback,
                            false,
                            !self.busy,
                            cx,
                        ))
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(muted))
                                .child("Archives are checked with SHA-256."),
                        ),
                ),
            );
        body.child(div().px_1().text_xs().text_color(rgb(muted)).child(
            "NVEncC downloads from rigaya's GitHub releases. FFmpeg Essentials comes from gyan.dev.",
        ))
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = THEMES[self.theme];
        let accent = t.accent;
        let muted = self.muted();
        let fg = self.fg();
        let edge = self.glass_edge();
        let page = match self.page {
            0 => self.queue_view(cx).into_any_element(),
            1 => self.export_view(cx).into_any_element(),
            2 => self.quality_view(cx).into_any_element(),
            3 => self.compare_view(cx).into_any_element(),
            4 => self.merge_view(cx).into_any_element(),
            5 => self.performance_view(cx).into_any_element(),
            6 => self.preset_view(cx).into_any_element(),
            _ => self.tools_view(cx).into_any_element(),
        };
        let page = div().child(page).with_animation(
            ("page-in", self.page),
            Animation::new(Duration::from_millis(240)).with_easing(gpui::ease_out_quint()),
            |el, d| {
                let d = d.clamp(0., 1.);
                el.opacity(0.10 + 0.90 * d).top(px((1. - d) * 10.))
            },
        );
        let total = self.jobs.len();
        let done = self.jobs.iter().filter(|j| j.result.is_some()).count();
        let pending = total - done;
        let queue_chip = if total > 0 {
            format!("{total} videos  ·  {done} done")
        } else {
            "Queue is empty".to_string()
        };
        let nav_badge = |i: usize| -> Option<String> {
            if i == 0 && total > 0 {
                Some(total.to_string())
            } else if i == 7 && !Path::new(&self.tools.nvencc).is_file() {
                Some("!".into())
            } else {
                None
            }
        };
        let glow_a = if t.light { 0.80 } else { 0.50 };
        let glow_b = if t.light { 0.70 } else { 0.38 };
        let glow_c = if t.light { 0.42 } else { 0.22 };
        div()
            .id("studio-root")
            .relative()
            .overflow_hidden()
            .size_full()
            .flex()
            .flex_col()
            .bg(gpui::linear_gradient(
                135.,
                gpui::linear_color_stop(alpha(t.back_a, 1.), 0.0),
                gpui::linear_color_stop(alpha(t.back_b, 1.), 1.0),
            ))
            .text_color(rgb(fg))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if !this.busy {
                    this.add_paths(paths.0.iter().cloned().collect());
                    cx.notify();
                }
            }))
            .child(self.glow(t.glow1, glow_a, 1100., None, Some(-320.), -420., 135.))
            .child(self.glow(t.glow2, glow_b, 1000., Some(-280.), None, -160., 225.))
            .child(self.glow(t.glow1, glow_c, 820., None, Some(160.), 520., 45.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_5()
                    .py_3()
                    .bg(self.chrome())
                    .border_b_1()
                    .border_color(edge)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(34.))
                            .h(px(34.))
                            .rounded_lg()
                            .bg(alpha(accent, 1.))
                            .border_1()
                            .border_color(alpha(0xffffff, 0.4))
                            .text_color(rgb(self.on_accent()))
                            .shadow(vec![
                                gpui::BoxShadow::new(px(0.), px(8.), alpha(accent, 0.45).into())
                                    .blur_radius(px(22.)),
                            ])
                            .child("VS"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().text_lg().child("VSR Studio"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child(format!(
                                        "Native GPUI workspace  ·  {}",
                                        env!("CARGO_PKG_VERSION")
                                    )),
                            ),
                    )
                    .child(self.pill(queue_chip, muted))
                    .child(self.button(
                        "theme",
                        format!("Theme · {}", t.name),
                        Action::Theme,
                        false,
                        true,
                        cx,
                    ))
                    .with_animation(
                        ("header-in", self.theme),
                        Animation::new(Duration::from_millis(340))
                            .with_easing(gpui::ease_out_quint()),
                        |el, d| el.opacity(d.clamp(0., 1.)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(224.))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .px_3()
                            .py_4()
                            .bg(self.chrome())
                            .border_r_1()
                            .border_color(edge)
                            .children(NAV_GROUPS.iter().enumerate().flat_map(
                                |(_, (group, items))| {
                                    let mut children: Vec<gpui::AnyElement> = Vec::new();
                                    children.push(
                                        div()
                                            .px_2()
                                            .pt_2()
                                            .pb_1()
                                            .text_xs()
                                            .text_color(rgb(muted))
                                            .child(*group)
                                            .into_any_element(),
                                    );
                                    for &i in *items {
                                        let warn = i == 7 && !Path::new(&self.tools.nvencc).is_file();
                                        children.push(self.nav_item(i, nav_badge(i), warn, cx));
                                    }
                                    children
                                },
                            ))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .px_2()
                                    .py_2()
                                    .text_xs()
                                    .text_color(rgb(muted))
                                    .child("Tip: drop video files or folders onto this window to add them."),
                            ),
                    )
                    .child(
                        div()
                            .id("workspace-scroll")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .px_6()
                            .py_5()
                            .child(page),
                    )
                    .with_animation(
                        ("main-in", self.theme),
                        Animation::new(Duration::from_millis(320))
                            .with_easing(gpui::ease_out_quint()),
                        |el, d| el.opacity(d.clamp(0., 1.)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_5()
                    .py_3()
                    .bg(self.chrome())
                    .border_t_1()
                    .border_color(edge)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(if self.busy {
                                        div()
                                            .w(px(8.))
                                            .h(px(8.))
                                            .rounded_full()
                                            .bg(alpha(accent, 1.))
                                            .with_animation(
                                                "busy-pulse",
                                                Animation::new(Duration::from_millis(1100))
                                                    .repeat_synced()
                                                    .with_easing(gpui::pulsating_between(0.35, 1.0)),
                                                |el, d| el.opacity(d.clamp(0., 1.)),
                                            )
                                            .into_any_element()
                                    } else {
                                        div()
                                            .w(px(8.))
                                            .h(px(8.))
                                            .rounded_full()
                                            .bg(alpha(muted, 0.7))
                                            .into_any_element()
                                    })
                                    .child(div().text_sm().text_color(rgb(fg)).child(self.status.clone())),
                            )
                            .child(if self.busy {
                                let fraction = self.progress.clamp(0., 100.) as f32 / 100.;
                                let mut row = div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        div()
                                            .w(px(360.))
                                            .h(px(8.))
                                            .rounded_full()
                                            .bg(alpha(0xffffff, if t.light { 0.45 } else { 0.16 }))
                                            .child(
                                                div()
                                                    .h(px(8.))
                                                    .rounded_full()
                                                    .bg(gpui::linear_gradient(
                                                        90.,
                                                        gpui::linear_color_stop(alpha(accent, 1.), 0.),
                                                        gpui::linear_color_stop(alpha(accent, 0.60), 1.),
                                                    ))
                                                    .with_spring(
                                                        "queue-progress",
                                                        SpringAnimation::new(SpringConfig::new(
                                                            170., 26., 1.,
                                                        ))
                                                        .to(fraction),
                                                        |el, v: f32| {
                                                            el.w(gpui::relative(v.clamp(0., 1.)))
                                                        },
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .min_w(px(44.))
                                            .text_xs()
                                            .text_color(rgb(accent))
                                            .child(format!("{:.0}%", self.progress.clamp(0., 100.))),
                                    );
                                if let Some(details) = self.progress_details() {
                                    row = row.child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(muted))
                                            .child(details),
                                    );
                                }
                                row
                            } else {
                                div().text_xs().text_color(rgb(muted)).child(if total == 0 {
                                    "Add videos on the Queue page to start.".to_string()
                                } else if pending == 0 {
                                    "All videos are exported. Open Compare frames or Combine to review them.".to_string()
                                } else {
                                    format!("{pending} of {total} videos ready to export. Settings are on the Export settings page.")
                                })
                            }),
                    )
                    .child(if self.busy {
                        self.button("cancel", "Cancel", Action::Cancel, false, true, cx)
                    } else {
                        self.button(
                            "export",
                            if pending > 0 {
                                format!("Export queue ({pending})")
                            } else {
                                "Export queue".into()
                            },
                            Action::Export(false),
                            true,
                            pending > 0,
                            cx,
                        )
                    })
                    .with_animation(
                        ("footer-in", self.theme),
                        Animation::new(Duration::from_millis(300))
                            .with_easing(gpui::ease_out_quint()),
                        |el, d| el.opacity(d.clamp(0., 1.)),
                    ),
            )
    }
}
