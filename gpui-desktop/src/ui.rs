use crate::{
    core::Options,
    services::{self, Event, History, Job, Preset, Tools},
};
use gpui::{
    ClipboardItem, Context, ExternalPaths, SharedString, Window, div, img, prelude::*, px, rgb,
};
use std::{
    path::{Path, PathBuf},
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
    "Compare",
    "Combine",
    "Performance",
    "Presets",
    "Tools",
];
const COLORS: [(u32, u32, u32, u32); 4] = [
    (0x10171e, 0x19242e, 0x87ddce, 0x263b44),
    (0x151719, 0x232629, 0xb7c6d8, 0x343e49),
    (0x171425, 0x251f38, 0xc4afff, 0x3c3157),
    (0xeef3f5, 0xffffff, 0x006b60, 0xd3eae6),
];
#[derive(Clone)]
enum Action {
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
    DeletePreset(usize),
    ExportPreset(usize),
    History,
    Retry(usize),
    ClearLog,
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
    progress: f64,
    status: String,
    log: String,
    presets: Vec<Preset>,
    history: Vec<History>,
    gpu: String,
    preflight: String,
    scene_source: String,
    metrics: String,
    frame: u64,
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
            progress: 0.,
            status: "Ready".into(),
            log: String::new(),
            presets: services::read_json("gpui-presets.json").unwrap_or_default(),
            history: services::read_json("gpui-history.json").unwrap_or_default(),
            gpu: String::new(),
            preflight: String::new(),
            scene_source: String::new(),
            metrics: String::new(),
            frame: 0,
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
                            Event::Job(job) => {
                                if let Some(j) = this.jobs.iter_mut().find(|j| j.id == job.id) {
                                    *j = job;
                                }
                                this.history =
                                    services::read_json("gpui-history.json").unwrap_or_default();
                            }
                            Event::Metadata(id, m) => {
                                if let Some(j) = this.jobs.iter_mut().find(|j| j.id == id) {
                                    j.metadata = m;
                                }
                            }
                            Event::Tools(t) => {
                                this.tools = t;
                                this.refresh_gpu();
                            }
                            Event::Frames(a, b) => this.images = Some((a, b)),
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
                                this.progress = if r.is_ok() { 100. } else { 0. };
                                this.status = r.unwrap_or_else(|e| {
                                    for j in &mut this.jobs {
                                        if j.status == "Encoding" || j.status == "Previewing" {
                                            j.status = "Stopped".into();
                                        }
                                    }
                                    e
                                });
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
        for p in paths {
            let files = if p.is_dir() {
                services::scan_folder(&p)
            } else {
                vec![p.to_string_lossy().into_owned()]
            };
            for source in files {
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
                if !self.tools.ffprobe.is_empty() {
                    let (exe, id, path, tx) = (
                        self.tools.ffprobe.clone(),
                        job.id.clone(),
                        job.source.clone(),
                        self.tx.clone(),
                    );
                    thread::spawn(move || {
                        if let Ok(m) = services::metadata(&exe, &path) {
                            let _ = tx.send(Event::Metadata(id, m));
                        }
                    });
                }
                self.jobs.push(job);
            }
        }
        self.status = format!("{} videos in queue", self.jobs.len());
    }
    fn load_frame(&mut self) {
        let Some(job) = self.selected_job().cloned() else {
            return;
        };
        let Some(target) = job.result.clone() else {
            self.status = "Select a completed export first.".into();
            return;
        };
        let tools = self.tools.clone();
        let dir = self.image_dir.path().to_owned();
        let frame = self.frame;
        let fps = self.fps;
        self.task(move |tx, _| {
            let (rate, total) = services::compare_info(&tools, &target)?;
            let t = frame as f64 / if fps > 0. { fps } else { rate };
            let (a, b) =
                services::frame_pair(&tools, &job.source, &target, job.preview_start + t, t, &dir)?;
            let _ = tx.send(Event::CompareInfo(rate, total));
            let _ = tx.send(Event::Frames(a, b));
            Ok("Comparison frame loaded.".into())
        });
    }
    fn export(&mut self, preview: bool) {
        if self.busy {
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
            "deband" => o.deband = (o.deband as i32 + delta).clamp(0, 31) as u32,
            "start" => o.start = (o.start + delta as f64 * 5.).clamp(0., 86400.),
            "length" => o.length = (o.length + delta as f64 * 5.).clamp(5., 120.),
            "clear_scenes" => {
                o.scenes.clear();
                o.scene_source = None;
            }
            _ => (),
        }
    }
    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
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
                    self.images = None;
                    self.load_frame();
                }
            }
            Action::Select(i) => {
                self.selected = Some(i);
                self.frame = 0;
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
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Videos", &["mp4", "mkv", "mov", "webm"])
                    .pick_files()
                {
                    self.add_paths(p);
                }
            }
            Action::AddFolder if !self.busy => {
                if let Some(p) = rfd::FileDialog::new().pick_folder() {
                    self.add_paths(vec![p]);
                }
            }
            Action::Output if !self.busy => {
                if let Some(i) = self.selected {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Video", &["mkv", "mp4"])
                        .set_file_name(
                            Path::new(&self.jobs[i].target)
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy(),
                        )
                        .save_file()
                    {
                        self.jobs[i].target = p.to_string_lossy().into_owned();
                        self.jobs[i].status = "Queued".into();
                        self.jobs[i].result = None;
                    }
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
                    match crate::core::args(&j.source, &j.target, &self.options) {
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
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Executable", &["exe"])
                    .pick_file()
                {
                    let s = p.to_string_lossy().into_owned();
                    match kind {
                        "nvencc" => self.tools.nvencc = s,
                        "ffmpeg" => self.tools.ffmpeg = s,
                        _ => self.tools.ffprobe = s,
                    }
                    self.status = services::write_json("tools.json", &self.tools)
                        .map(|_| "Tool path saved.".into())
                        .unwrap_or_else(|e| e);
                }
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
                if let Some(j) = self.selected_job().cloned() {
                    self.scene_source = j.source.clone();
                    let tools = self.tools.clone();
                    let q = self.options.cq;
                    self.status = "Detecting scenes…".into();
                    self.task(move |tx, c| {
                        let zones = services::scenes(&tools, &j.source, 10., q, &c)?;
                        let _ = tx.send(Event::Scenes(zones));
                        Ok("Scene detection complete.".into())
                    });
                }
            }
            Action::Scene(i, d) => {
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
                let jobs: Vec<_> = self
                    .jobs
                    .iter()
                    .filter(|j| j.status == "Done" && j.result.is_some())
                    .cloned()
                    .collect();
                if jobs.len() < 2 {
                    self.status = "Complete two full exports first.".into();
                } else if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Video", &["mkv", "mp4"])
                    .set_file_name("combined.mkv")
                    .save_file()
                {
                    let tools = self.tools.clone();
                    self.status = "Combining exports…".into();
                    self.task(move |_, c| {
                        services::merge(&tools, &jobs, &p.to_string_lossy(), normalize, &c)
                            .map(|p| format!("Combined video saved: {p}"))
                    });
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
                                services::compare_info(&tools, &file).unwrap_or((24., 0));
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
            Action::SavePreset => {
                if let Some(p) = rfd::FileDialog::new()
                    .set_file_name("My preset.json")
                    .add_filter("JSON", &["json"])
                    .save_file()
                {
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
            }
            Action::ImportPreset => {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
                {
                    match std::fs::read(p)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Preset>(&b).ok())
                    {
                        Some(v) => {
                            if crate::core::args("in", "out.mkv", &v.options).is_ok() {
                                self.presets.push(v);
                                let _ = services::write_json("gpui-presets.json", &self.presets);
                                self.status = "Preset imported.".into();
                            } else {
                                self.status = "Invalid preset settings.".into();
                            }
                        }
                        None => self.status = "Invalid preset JSON.".into(),
                    }
                }
            }
            Action::ApplyPreset(i) => {
                self.options = self.presets[i].options.clone();
                self.page = 1;
                self.status = "Preset applied.".into();
            }
            Action::DeletePreset(i) => {
                self.presets.remove(i);
                let _ = services::write_json("gpui-presets.json", &self.presets);
            }
            Action::ExportPreset(i) => {
                if let Some(p) = rfd::FileDialog::new()
                    .set_file_name(format!("{}.json", self.presets[i].name))
                    .save_file()
                {
                    self.status =
                        std::fs::write(p, serde_json::to_vec_pretty(&self.presets[i]).unwrap())
                            .map(|_| "Preset exported.".into())
                            .unwrap_or_else(|e| e.to_string());
                }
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
            _ => (),
        }
        cx.notify();
    }
}

impl Studio {
    fn fg(&self) -> u32 {
        if self.theme == 3 { 0x172a33 } else { 0xe7eef3 }
    }
    fn muted(&self) -> u32 {
        if self.theme == 3 { 0x465d68 } else { 0xa3b5c2 }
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
        let (_, panel, accent, selected) = COLORS[self.theme];
        let b = div()
            .id(SharedString::from(id.into()))
            .px_3()
            .py_2()
            .rounded_md()
            .text_sm()
            .bg(rgb(if active { accent } else { selected }))
            .text_color(rgb(if active {
                if self.theme == 3 { 0xffffff } else { 0x14212a }
            } else {
                self.fg()
            }))
            .child(label.into());
        let _ = panel;
        if enabled {
            b.cursor_pointer()
                .hover(move |s| s.bg(rgb(accent)).text_color(rgb(0x14212a)))
                .on_click(
                    cx.listener(move |this, _, window, cx| this.act(action.clone(), window, cx)),
                )
                .into_any_element()
        } else {
            b.opacity(0.45).into_any_element()
        }
    }
    fn heading(&self, title: &str, subtitle: &str) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_2xl()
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
    fn field_row(
        &self,
        key: &'static str,
        label: &str,
        value: String,
        help: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (_, panel, _, _) = COLORS[self.theme];
        div()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded_lg()
            .bg(rgb(panel))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(self.fg()))
                            .child(label.to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(self.muted()))
                            .child(help.to_string()),
                    ),
            )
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
                    .text_color(rgb(COLORS[self.theme].2))
                    .child(value),
            )
            .child(self.button(
                format!("{key}-plus"),
                "+",
                Action::Field(key, 1),
                false,
                true,
                cx,
            ))
    }
    fn queue_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Batch queue",
                "Add local videos and arrange their export order.",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.button("add", "Add videos", Action::AddFiles, true, !self.busy, cx))
                    .child(self.button(
                        "folder",
                        "Add folder",
                        Action::AddFolder,
                        false,
                        !self.busy,
                        cx,
                    ))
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
                    )),
            );
        if self.jobs.is_empty() {
            body = body.child(
                div()
                    .p_8()
                    .rounded_lg()
                    .bg(rgb(COLORS[self.theme].1))
                    .text_color(rgb(self.muted()))
                    .child("Drop videos or folders here, or use Add videos."),
            );
        }
        for (i, j) in self.jobs.iter().enumerate() {
            let selected = self.selected == Some(i);
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(if selected {
                        COLORS[self.theme].3
                    } else {
                        COLORS[self.theme].1
                    }))
                    .child(self.button(
                        format!("select-{i}"),
                        format!("{:02}", i + 1),
                        Action::Select(i),
                        selected,
                        true,
                        cx,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div().text_sm().text_color(rgb(self.fg())).child(
                                    Path::new(&j.source)
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy()
                                        .into_owned(),
                                ),
                            )
                            .child(div().text_xs().text_color(rgb(self.muted())).child(
                                if j.metadata.is_empty() {
                                    j.source.clone()
                                } else {
                                    j.metadata.clone()
                                },
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(self.muted()))
                                    .child(format!("Output  ·  {}", j.target)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(COLORS[self.theme].2))
                            .child(j.status.clone()),
                    )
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
                    )),
            );
        }
        body.child(
            div()
                .flex()
                .gap_2()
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
                .child(self.button(
                    "combine",
                    "Arrange & combine",
                    Action::Page(4),
                    false,
                    true,
                    cx,
                )),
        )
    }
    fn export_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let o = &self.options;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.heading(
                "Export settings",
                "Configure resolution, encoding and output streams.",
            ))
            .child(
                div().flex().gap_2().children(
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
                ),
            )
            .child(self.field_row(
                "resolution",
                "Resolution",
                format!("{} × {}", o.width, o.height),
                "Cycle through 1080p, 1440p, 4K and 8K.",
                cx,
            ))
            .child(self.field_row(
                "width",
                "Custom width",
                o.width.to_string(),
                "Adjust width in 16-pixel steps.",
                cx,
            ))
            .child(self.field_row(
                "height",
                "Custom height",
                o.height.to_string(),
                "Adjust height in 16-pixel steps.",
                cx,
            ))
            .child(self.field_row(
                "aspect",
                "Aspect ratio",
                o.aspect.clone(),
                "Fit preserves source proportions.",
                cx,
            ))
            .child(self.field_row(
                "algorithm",
                "Resize filter",
                o.algorithm.clone(),
                "RTX VSR, Lanczos or NPP linear.",
                cx,
            ))
            .child(self.field_row(
                "vsr",
                "VSR quality",
                o.quality.to_string(),
                "Quality level 1–4.",
                cx,
            ))
            .child(self.field_row(
                "strength",
                "VSR strength",
                format!("{:.1}", o.strength),
                "Enhancement strength from 0 to 1.",
                cx,
            ))
            .child(self.field_row(
                "codec",
                "Codec",
                o.codec.clone(),
                "HEVC or AV1, depending on GPU support.",
                cx,
            ))
            .child(self.field_row(
                "depth",
                "Bit depth",
                o.depth.to_string(),
                "8-bit or 10-bit output.",
                cx,
            ))
            .child(self.field_row(
                "rate",
                "Rate control",
                o.rate_mode.clone(),
                "Quality VBR, bitrate VBR or CBR.",
                cx,
            ))
            .child(self.field_row(
                "cq",
                "VBR quality",
                format!("{:.1}", o.cq),
                "Lower values generally preserve more detail.",
                cx,
            ))
            .child(self.field_row(
                "bitrate",
                "Bitrate",
                format!("{} kb/s", o.bitrate),
                "Used for bitrate VBR and CBR.",
                cx,
            ))
            .child(self.field_row(
                "maxrate",
                "Maximum bitrate",
                format!("{} kb/s", o.maxrate),
                "Zero uses the encoder default.",
                cx,
            ))
            .child(self.field_row(
                "preset",
                "Encoder preset",
                o.preset.clone(),
                "P1 favors speed, P7 favors quality.",
                cx,
            ))
            .child(self.field_row(
                "lookahead",
                "Lookahead",
                o.lookahead.to_string(),
                "Number of future frames.",
                cx,
            ))
            .child(self.field_row(
                "multipass",
                "Multipass",
                o.multipass.clone(),
                "Choose encoder multipass analysis.",
                cx,
            ))
            .child(self.field_row(
                "gop",
                "GOP length",
                o.gop.to_string(),
                "Zero uses the encoder default.",
                cx,
            ))
            .child(self.field_row(
                "aq",
                "Spatial AQ",
                o.aq.to_string(),
                "Adaptive quantization within frames.",
                cx,
            ))
            .child(self.field_row(
                "taq",
                "Temporal AQ",
                o.temporal_aq.to_string(),
                "Adaptive quantization across frames.",
                cx,
            ))
            .child(self.field_row("audio", "Audio", o.audio.clone(), "Copy or encode AAC.", cx))
            .child(self.field_row(
                "audio_rate",
                "Audio bitrate",
                format!("{} kb/s", o.audio_bitrate),
                "AAC bitrate per track.",
                cx,
            ))
            .child(self.field_row(
                "hdr",
                "Color metadata",
                o.preserve.to_string(),
                "Preserve source color and static HDR tags.",
                cx,
            ))
            .child(self.field_row(
                "subs",
                "Subtitles",
                o.subtitles.to_string(),
                "Copy compatible subtitle tracks.",
                cx,
            ))
            .child(self.field_row(
                "chapters",
                "Chapters",
                o.chapters.to_string(),
                "Copy source chapters.",
                cx,
            ))
            .child(self.field_row(
                "start",
                "Preview start",
                format!("{:.0}s", o.start),
                "Seek position for preview clips.",
                cx,
            ))
            .child(self.field_row(
                "length",
                "Preview length",
                format!("{:.0}s", o.length),
                "Duration of preview clips.",
                cx,
            ))
    }
    fn quality_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let o = &self.options;
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Video quality",
                "Filters, scene quality zones and reference metrics.",
            ))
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
            ))
            .child(self.field_row(
                "deband",
                "Debanding",
                o.deband.to_string(),
                "Higher thresholds can soften edges.",
                cx,
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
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
                    )),
            );
        if !self.metrics.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(rgb(COLORS[self.theme].2))
                    .child(self.metrics.clone()),
            );
        }
        body = body.child(div().text_xs().text_color(rgb(self.muted())).child("Metrics compare against a Lanczos-scaled reference. Scene quality applies to the scanned source on full exports."));
        for (i, z) in o.scenes.iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .bg(rgb(COLORS[self.theme].1))
                    .child(div().flex_1().text_sm().child(format!(
                        "Scene {}  ·  {:.2}–{:.2}s  ·  CQ {}",
                        i + 1,
                        z.start,
                        z.end,
                        z.quality
                    )))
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
            );
        }
        body
    }
    fn compare_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Frame comparison",
                "Inspect the source and output at the same timestamp.",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.button(
                        "load-frame",
                        "Load frame",
                        Action::Frame(0),
                        true,
                        !self.busy,
                        cx,
                    ))
                    .child(self.button("prev", "← Frame", Action::Frame(-1), false, !self.busy, cx))
                    .child(self.button("next", "Frame →", Action::Frame(1), false, !self.busy, cx))
                    .child(self.button(
                        "play",
                        if self.playing { "Pause" } else { "Play" },
                        Action::Play,
                        false,
                        self.frames > 1,
                        cx,
                    ))
                    .child(self.button("zoom", "Zoom", Action::Zoom, false, true, cx))
                    .child(self.button(
                        "fullscreen",
                        "Fullscreen",
                        Action::Fullscreen,
                        false,
                        true,
                        cx,
                    )),
            )
            .child(div().text_sm().text_color(rgb(self.muted())).child(format!(
                "Frame {} / {}  ·  {:.3} fps  ·  Zoom {}%",
                self.frame + 1,
                self.frames,
                self.fps,
                [100, 150, 200][self.zoom]
            )));
        if let Some((a, b)) = &self.images {
            body = body.child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child("Source")
                            .child(
                                img(PathBuf::from(a))
                                    .w_full()
                                    .h(px(320. * [1., 1.5, 2.][self.zoom])),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child("Output")
                            .child(
                                img(PathBuf::from(b))
                                    .w_full()
                                    .h(px(320. * [1., 1.5, 2.][self.zoom])),
                            ),
                    ),
            );
        } else {
            body = body.child(
                div()
                    .p_5()
                    .bg(rgb(COLORS[self.theme].1))
                    .child("Select a completed export in Queue, then load a frame."),
            );
        }
        body
    }
    fn merge_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_3().child(self.heading(
            "Combine exports",
            "Reorder the queue, then join completed full exports. Original files are retained.",
        ));
        for (i, j) in self.jobs.iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(COLORS[self.theme].1))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(COLORS[self.theme].2))
                            .child(format!("{:02}", i + 1)),
                    )
                    .child(
                        div().flex_1().text_sm().child(
                            Path::new(&j.source)
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(self.muted()))
                            .child(j.status.clone()),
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
            );
        }
        body.child(div().flex().gap_2()
            .child(self.button("merge-copy","Combine · stream copy",Action::Merge(false),true,!self.busy,cx))
            .child(self.button("merge-normal","Combine · normalize SDR",Action::Merge(true),false,!self.busy,cx)))
            .child(div().text_xs().text_color(rgb(self.muted())).child("Stream copy requires matching streams. SDR normalization re-encodes to the first export's size and frame rate, using the first audio track or silence."))
    }
    fn performance_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Export & performance",
                "GPU telemetry, VSR benchmarks, export history and process logs.",
            ))
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(COLORS[self.theme].1))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_lg().child("GPU dashboard"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(self.muted()))
                            .child(self.gpu.clone()),
                    )
                    .child(self.button(
                        "gpu-refresh",
                        "Refresh GPU",
                        Action::CheckGpu,
                        false,
                        true,
                        cx,
                    )),
            )
            .child(self.button(
                "benchmark",
                "Benchmark VSR levels",
                Action::Benchmark,
                true,
                !self.busy && self.selected.is_some(),
                cx,
            ));
        for s in &self.benchmark {
            body = body.child(div().p_2().bg(rgb(COLORS[self.theme].1)).child(s.clone()));
        }
        body = body
            .child(self.heading(
                "Export history",
                "Requeue previous exports with their saved settings.",
            ))
            .child(self.button(
                "history-refresh",
                "Refresh history",
                Action::History,
                false,
                true,
                cx,
            ));
        for (i, h) in self.history.iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(COLORS[self.theme].1))
                    .child(div().flex_1().text_sm().child(format!(
                            "{}  ·  {}",
                            Path::new(&h.target)
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy(),
                            h.status
                        )))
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
                .child(div().text_lg().child("Process log"))
                .child(self.button("clear-log", "Clear", Action::ClearLog, false, true, cx)),
        )
        .child(
            div()
                .p_3()
                .rounded_lg()
                .bg(rgb(0x0d151b))
                .text_color(rgb(0xb8d5d1))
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
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Presets",
                "Save, apply and exchange reusable JSON settings.",
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(self.button(
                        "save-preset",
                        "Save current preset",
                        Action::SavePreset,
                        true,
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
                    )),
            );
        for (i, p) in self.presets.iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(COLORS[self.theme].1))
                    .child(div().flex_1().text_sm().child(p.name.clone()))
                    .child(self.button(
                        format!("apply-{i}"),
                        "Apply",
                        Action::ApplyPreset(i),
                        false,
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
            );
        }
        body
    }
    fn tools_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.heading(
                "Local tools",
                "Configure executables or download the video tools to Local AppData.",
            ))
            .child(self.button(
                "download-tools",
                "Download NVEncC + FFmpeg / ffprobe",
                Action::Download,
                true,
                !self.busy,
                cx,
            ));
        for (key, label, path) in [
            ("nvencc", "NVEncC", &self.tools.nvencc),
            ("ffmpeg", "FFmpeg", &self.tools.ffmpeg),
            ("ffprobe", "ffprobe", &self.tools.ffprobe),
        ] {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(COLORS[self.theme].1))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_sm().child(label))
                            .child(div().text_xs().text_color(rgb(self.muted())).child(
                                if path.is_empty() {
                                    "Not configured".into()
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
            );
        }
        body.child(
            div().p_3().rounded_lg().bg(rgb(COLORS[self.theme].1))
                .child(div().text_lg().child("Runtime checks"))
                .child(div().text_sm().text_color(rgb(self.muted())).child(self.preflight.clone()))
                .child(self.button("refresh-checks", "Run checks again", Action::CheckGpu, false, true, cx)),
        ).child(self.button("fallback", "Use Lanczos for testing", Action::Fallback, false, !self.busy, cx))
         .child(div().text_xs().text_color(rgb(self.muted())).child("NVEncC downloads from rigaya’s GitHub releases. FFmpeg Essentials comes from gyan.dev. Archives are verified with SHA-256."))
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (bg, panel, accent, selected) = COLORS[self.theme];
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
        div()
            .id("studio-root")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(bg))
            .text_color(rgb(self.fg()))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if !this.busy {
                    this.add_paths(paths.0.iter().cloned().collect());
                    cx.notify();
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_5()
                    .py_3()
                    .bg(rgb(panel))
                    .child(
                        div()
                            .w(px(38.))
                            .h(px(38.))
                            .rounded_lg()
                            .bg(rgb(accent))
                            .text_color(rgb(0x14212a))
                            .flex()
                            .items_center()
                            .justify_center()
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
                                    .text_color(rgb(self.muted()))
                                    .child("Native GPUI workspace  ·  3.0.0"),
                            ),
                    )
                    .child(self.button("theme", "Switch theme", Action::Theme, false, true, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .w(px(196.))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .p_3()
                            .bg(rgb(panel))
                            .child(
                                div()
                                    .px_2()
                                    .py_3()
                                    .text_xs()
                                    .text_color(rgb(self.muted()))
                                    .child("WORKSPACE"),
                            )
                            .children(PAGES.iter().enumerate().map(|(i, s)| {
                                self.button(
                                    format!("nav-{i}"),
                                    *s,
                                    Action::Page(i),
                                    self.page == i,
                                    true,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        div()
                            .id("workspace-scroll")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .p_5()
                            .child(page),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_5()
                    .py_3()
                    .bg(rgb(panel))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(self.fg()))
                                    .child(self.status.clone()),
                            )
                            .child(
                                div()
                                    .w(px(220.))
                                    .h(px(5.))
                                    .rounded_full()
                                    .bg(rgb(selected))
                                    .child(
                                        div()
                                            .w(px(
                                                220. * self.progress.clamp(0., 100.) as f32 / 100.
                                            ))
                                            .h(px(5.))
                                            .rounded_full()
                                            .bg(rgb(accent)),
                                    ),
                            ),
                    )
                    .child(if self.busy {
                        self.button("cancel", "Cancel", Action::Cancel, false, true, cx)
                    } else {
                        self.button(
                            "export",
                            "Export queue",
                            Action::Export(false),
                            true,
                            !self.jobs.is_empty(),
                            cx,
                        )
                    }),
            )
    }
}
