use crate::core::{self, Options};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::Duration,
};
use walkdir::WalkDir;

pub type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
pub fn root() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("VSR Studio")
}
pub fn read_json<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(root().join(name)).ok()?).ok()
}
pub fn write_json<T: Serialize>(name: &str, value: &T) -> Result<()> {
    fs::create_dir_all(root()).map_err(err)?;
    let mut file = tempfile::NamedTempFile::new_in(root()).map_err(err)?;
    serde_json::to_writer_pretty(&mut file, value).map_err(err)?;
    file.flush().map_err(err)?;
    file.persist(root().join(name)).map_err(err)?;
    Ok(())
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tools {
    pub nvencc: String,
    pub ffmpeg: String,
    pub ffprobe: String,
}
fn find(name: &str) -> String {
    let mut dirs = vec![root().join("tools")];
    if let Ok(exe) = env::current_exe() {
        if let Some(p) = exe.parent() {
            dirs.push(p.into());
            dirs.push(p.join("tools"));
        }
    }
    if let Some(path) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path));
    }
    dirs.iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}
pub fn load_tools() -> Tools {
    let mut t: Tools = read_json("tools.json").unwrap_or_default();
    for (p, n) in [
        (&mut t.nvencc, "NVEncC64.exe"),
        (&mut t.ffmpeg, "ffmpeg.exe"),
        (&mut t.ffprobe, "ffprobe.exe"),
    ] {
        if !Path::new(p).is_file() {
            *p = find(n);
        }
    }
    t
}
pub fn default_options() -> Options {
    Options {
        auto_mask: 0,
        scene_threshold: 10.,
        width: 3840,
        height: 2160,
        algorithm: "ngx-vsr".into(),
        quality: 4,
        strength: 0.7,
        codec: "hevc".into(),
        cq: 18.0,
        maxrate: 0,
        audio: "copy".into(),
        preserve: true,
        preview: false,
        start: 0.0,
        length: 20.0,
        aspect: "fit".into(),
        preset: "P6".into(),
        rate_mode: "quality".into(),
        bitrate: 12000,
        multipass: "none".into(),
        aq: true,
        temporal_aq: false,
        lookahead: 16,
        gop: 0,
        depth: 10,
        audio_bitrate: 192,
        subtitles: false,
        chapters: false,
        deinterlace: "off".into(),
        denoise: 0.0,
        deband: 0,
        scenes: vec![],
        scene_source: None,
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub source: String,
    pub target: String,
    pub status: String,
    pub metadata: String,
    #[serde(default)]
    pub info: SourceInfo,
    pub result: Option<String>,
    pub preview_start: f64,
}
impl Job {
    pub fn new(source: String) -> Self {
        let p = Path::new(&source);
        let target = p.with_file_name(format!(
            "{}_upscaled.mkv",
            p.file_stem().unwrap_or_default().to_string_lossy()
        ));
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            source,
            target: target.to_string_lossy().into_owned(),
            status: "Queued".into(),
            metadata: String::new(),
            info: SourceInfo::default(),
            result: None,
            preview_start: 0.0,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub options: Options,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct History {
    pub source: String,
    pub target: String,
    pub options: Options,
    pub timestamp: u64,
    pub status: String,
}
pub enum Event {
    Picked(Picker, Vec<PathBuf>),
    PickError,
    Scanned(Vec<String>),
    Log(String),
    Progress(f64),
    Job(Job),
    Metadata(String, String, SourceInfo),
    Finished(Result<String>),
    Tools(Tools),
    Frames(String, String),
    CompareInfo(f64, u64),
    Scenes(Vec<core::SceneZone>),
    Metrics(String),
    Gpu(String),
    Benchmark(Vec<String>),
    Preflight(String),
}

#[derive(Clone)]
pub enum Picker {
    Videos,
    Folder,
    Output(String, String),
    Tool(&'static str),
    Merge(bool),
    SavePreset,
    ImportPreset,
    ExportPreset(Preset),
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct SourceInfo {
    pub width: u32,
    pub height: u32,
    pub interlaced: bool,
    pub bitrate: u64,
    pub fps: f64,
}
pub fn scan_folder(folder: &Path) -> Vec<String> {
    WalkDir::new(folder)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(|x| {
                        ["mp4", "mkv", "mov", "webm"].contains(&x.to_ascii_lowercase().as_str())
                    })
                    .unwrap_or(false)
        })
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect()
}
pub fn probe(exe: &str, file: &str) -> Result<Value> {
    let p = quiet(&mut Command::new(exe))
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-show_data_hash",
            "sha256",
            "-of",
            "json",
            file,
        ])
        .output()
        .map_err(err)?;
    if !p.status.success() {
        return Err(String::from_utf8_lossy(&p.stderr).into_owned());
    }
    serde_json::from_slice(&p.stdout).map_err(err)
}
pub fn metadata(exe: &str, file: &str) -> Result<(String, SourceInfo)> {
    let v = probe(exe, file)?;
    let streams = v["streams"].as_array().ok_or("No streams.")?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .ok_or("No video stream.")?;
    let audio = streams
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .count();
    let rate = video["avg_frame_rate"].as_str().unwrap_or("?");
    let fps = rate
        .split_once('/')
        .and_then(|(a, b)| {
            let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
            (b > 0.).then_some(a / b)
        })
        .map(|n| format!("{n:.2}"))
        .unwrap_or_else(|| rate.into());
    let duration = v["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .map(|n| format!("{:.1}s", n))
        .unwrap_or_else(|| "?".into());
    let color = ["color_primaries", "color_transfer", "color_space"]
        .into_iter()
        .map(|k| video[k].as_str().unwrap_or("?"))
        .collect::<Vec<_>>()
        .join("/");
    let coded_width = video["width"].as_u64().unwrap_or(0) as u32;
    let sar = video["sample_aspect_ratio"]
        .as_str()
        .and_then(|s| s.split_once(':'))
        .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?))
        .filter(|n| n.is_finite() && *n > 0. && *n <= 10.)
        .unwrap_or(1.);
    let info = SourceInfo {
        width: (coded_width as f64 * sar).round() as u32,
        height: video["height"].as_u64().unwrap_or(0) as u32,
        interlaced: matches!(
            video["field_order"].as_str(),
            Some("tt" | "bb" | "tb" | "bt")
        ),
        bitrate: video["bit_rate"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        fps: rate
            .split_once('/')
            .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?))
            .filter(|n| n.is_finite() && *n > 0.)
            .unwrap_or(24.),
    };
    Ok((
        format!(
            "{} × {}  ·  {}  ·  {} fps  ·  {}  ·  {} audio  ·  {}",
            video["width"],
            video["height"],
            video["codec_name"].as_str().unwrap_or("?"),
            fps,
            duration,
            audio,
            color
        ),
        info,
    ))
}
fn read_log<R: Read + Send + 'static>(mut stream: R, tx: Sender<Event>) {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]).into_owned();
                    for (i, c) in text.char_indices() {
                        if c == '%' {
                            let digits: String = text[..i]
                                .chars()
                                .rev()
                                .take_while(|x| x.is_ascii_digit() || *x == '.')
                                .collect::<String>()
                                .chars()
                                .rev()
                                .collect();
                            if let Ok(n) = digits.parse::<f64>() {
                                let _ = tx.send(Event::Progress(n.clamp(0., 100.)));
                            }
                        }
                    }
                    let _ = tx.send(Event::Log(text));
                }
            }
        }
    });
}
pub fn encode(
    mut job: Job,
    tools: &Tools,
    mut options: Options,
    preview: bool,
    cancel: &AtomicBool,
    tx: &Sender<Event>,
) -> Result<Job> {
    if !Path::new(&tools.nvencc).is_file() {
        return Err("Configure NVEncC in Tools first.".into());
    }
    if !Path::new(&job.source).is_file() {
        return Err("Source file is missing.".into());
    }
    let target = if preview {
        let p = Path::new(&job.target);
        p.with_file_name(format!(
            "{}_preview_{}.{}",
            p.file_stem().unwrap_or_default().to_string_lossy(),
            uuid::Uuid::new_v4(),
            p.extension().unwrap_or_default().to_string_lossy()
        ))
    } else {
        PathBuf::from(&job.target)
    };
    core::validate_target(&target)?;
    if job.info.width == 0 && !tools.ffprobe.is_empty() {
        if let Ok((_, info)) = metadata(&tools.ffprobe, &job.source) {
            job.info = info;
        }
    }
    options = resolve_options(options, &job.info);
    options.preview = preview;
    if options.scene_source.as_deref() != Some(job.source.as_str()) {
        options.scenes.clear();
    }
    if options.auto_mask & core::AUTO_SCENES != 0 && !preview {
        if tools.ffmpeg.is_empty() || tools.ffprobe.is_empty() {
            return Err("Automatic scene quality requires FFmpeg and ffprobe.".into());
        }
        let _ = tx.send(Event::Log(
            "Analyzing scenes for automatic quality…\n".into(),
        ));
        let scan = scenes(
            tools,
            &job.source,
            options.scene_threshold,
            options.cq,
            cancel,
        )?;
        if scan.detected > scan.zones.len() {
            let _ = tx.send(Event::Log(format!(
                "Grouped {} detected scenes into {} quality zones.\n",
                scan.detected,
                scan.zones.len()
            )));
        }
        options.scenes = scan.zones;
        for zone in &mut options.scenes {
            if zone.end - zone.start < 3. {
                zone.quality = (options.cq - 1.).max(0.);
            }
        }
        options.scene_source = Some(job.source.clone());
        options.rate_mode = "quality".into();
    }
    let temp = target.with_file_name(format!(
        ".{}.partial.{}",
        uuid::Uuid::new_v4(),
        target.extension().unwrap().to_string_lossy()
    ));
    let args = core::args(&job.source, &temp.to_string_lossy(), &options)?;
    let command = std::iter::once(tools.nvencc.clone())
        .chain(args.clone())
        .map(|s| core::quote(&s))
        .collect::<Vec<_>>()
        .join(" ");
    let _ = tx.send(Event::Log(format!("\n{command}\n")));
    let mut child = quiet(&mut Command::new(&tools.nvencc))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(err)?;
    if let Some(s) = child.stdout.take() {
        read_log(s, tx.clone());
    }
    if let Some(s) = child.stderr.take() {
        read_log(s, tx.clone());
    }
    let status = loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&temp);
            return Err("Export cancelled.".into());
        }
        if let Some(s) = child.try_wait().map_err(err)? {
            break s;
        }
        thread::sleep(Duration::from_millis(100));
    };
    if !status.success() {
        let _ = fs::remove_file(&temp);
        return Err("NVEncC failed. Check the process log. For NGX errors, verify your RTX driver and NVEncC DLLs or try Lanczos.".into());
    }
    if let Err(e) = core::publish(&temp, &target) {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    job.status = if preview { "Preview ready" } else { "Done" }.into();
    job.result = Some(target.to_string_lossy().into_owned());
    job.preview_start = if preview { options.start } else { 0.0 };
    Ok(job)
}

pub fn resolve_options(mut o: Options, info: &SourceInfo) -> Options {
    if o.aspect == "fit" {
        (o.width, o.height) = core::fit_dimensions(o.width, o.height, info.width, info.height);
    }
    let pixels = info.width as u64 * info.height as u64;
    let low_bitrate = pixels > 0
        && info.fps > 0.
        && info.bitrate > 0
        && (info.bitrate as f64 / pixels as f64 / info.fps) < 0.065;
    if o.auto_mask & core::AUTO_VSR != 0 {
        o.quality = if pixels >= 2_073_600 { 3 } else { 4 };
    }
    if o.auto_mask & core::AUTO_STRENGTH != 0 {
        o.strength = if low_bitrate { 0.5 } else { 0.7 };
    }
    if o.auto_mask & core::AUTO_CQ != 0 {
        o.cq = if pixels >= 8_294_400 { 20. } else { 18. };
    }
    if o.auto_mask & core::AUTO_DEINT != 0 {
        o.deinterlace = if info.interlaced { "auto" } else { "off" }.into();
    }
    if o.auto_mask & core::AUTO_DENOISE != 0 {
        o.denoise = if low_bitrate { 0.5 } else { 0. };
    }
    if o.auto_mask & core::AUTO_DEBAND != 0 {
        o.deband = if low_bitrate { 3 } else { 0 };
    }
    o
}
pub fn queue(
    jobs: Vec<Job>,
    tools: Tools,
    options: Options,
    preview: bool,
    cancel: Arc<AtomicBool>,
    tx: Sender<Event>,
) {
    thread::spawn(move || {
        for mut job in jobs {
            if cancel.load(Ordering::SeqCst) {
                let _ = tx.send(Event::Finished(Err("Export cancelled.".into())));
                return;
            }
            job.status = if preview { "Previewing" } else { "Encoding" }.into();
            let _ = tx.send(Event::Job(job.clone()));
            match encode(job, &tools, options.clone(), preview, &cancel, &tx) {
                Ok(job) => {
                    let mut history: Vec<History> =
                        read_json("gpui-history.json").unwrap_or_default();
                    history.insert(
                        0,
                        History {
                            source: job.source.clone(),
                            target: job.result.clone().unwrap_or_default(),
                            options: options.clone(),
                            timestamp: std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs(),
                            status: job.status.clone(),
                        },
                    );
                    history.truncate(100);
                    let _ = write_json("gpui-history.json", &history);
                    let _ = tx.send(Event::Job(job));
                }
                Err(e) => {
                    let _ = tx.send(Event::Finished(Err(e)));
                    return;
                }
            }
        }
        let _ = tx.send(Event::Finished(Ok("Queue finished.".into())));
    });
}

fn output(exe: &str, args: &[&str]) -> Result<std::process::Output> {
    let p = quiet(&mut Command::new(exe))
        .args(args)
        .output()
        .map_err(err)?;
    if !p.status.success() {
        return Err(String::from_utf8_lossy(&p.stderr).into_owned());
    }
    Ok(p)
}
fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent("VSR-Studio-GPUI")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(900))
        .build()
        .map_err(err)
}

fn wait_cancel<T>(
    runtime: &tokio::runtime::Runtime,
    cancel: &AtomicBool,
    future: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    runtime.block_on(async {
        let mut future = std::pin::pin!(future);
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("Download cancelled.".into());
            }
            if let Ok(result) = tokio::time::timeout(Duration::from_millis(100), &mut future).await
            {
                return result;
            }
        }
    })
}
fn extractor() -> Result<PathBuf> {
    let dir = root().join("tools").join("7zip");
    fs::create_dir_all(&dir).map_err(err)?;
    for (name, bytes) in [
        ("7z.exe", include_bytes!("../vendor/7zip/7z.exe").as_slice()),
        ("7z.dll", include_bytes!("../vendor/7zip/7z.dll").as_slice()),
        (
            "License.txt",
            include_bytes!("../vendor/7zip/License.txt").as_slice(),
        ),
    ] {
        if !dir.join(name).is_file() {
            fs::write(dir.join(name), bytes).map_err(err)?;
        }
    }
    Ok(dir.join("7z.exe"))
}
pub fn install_tools(
    mut tools: Tools,
    nv: bool,
    ff: bool,
    cancel: &AtomicBool,
    tx: &Sender<Event>,
) -> Result<Tools> {
    let client = client()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(err)?;
    let root = root().join("tools");
    fs::create_dir_all(&root).map_err(err)?;
    for kind in [("NVEncC", nv), ("FFmpeg", ff)]
        .into_iter()
        .filter(|x| x.1)
        .map(|x| x.0)
    {
        let _ = tx.send(Event::Progress(-1.));
        let _ = tx.send(Event::Log(format!("Connecting to download {kind}...")));
        if cancel.load(Ordering::SeqCst) {
            return Err("Download cancelled.".into());
        }
        let (url, digest) = if kind == "NVEncC" {
            let data: Value = wait_cancel(&runtime, cancel, async {
                client
                    .get("https://api.github.com/repos/rigaya/NVEnc/releases/latest")
                    .send()
                    .await
                    .map_err(err)?
                    .error_for_status()
                    .map_err(err)?
                    .json()
                    .await
                    .map_err(err)
            })?;
            let a = data["assets"]
                .as_array()
                .and_then(|a| {
                    a.iter().find(|v| {
                        let n = v["name"].as_str().unwrap_or("");
                        n.starts_with("NVEncC_") && n.ends_with("_x64.7z")
                    })
                })
                .ok_or("NVEncC release archive not found.")?;
            let url = a["browser_download_url"].as_str().unwrap_or("").to_string();
            let hash = a["digest"]
                .as_str()
                .unwrap_or("")
                .strip_prefix("sha256:")
                .unwrap_or("")
                .to_string();
            if !url.starts_with("https://github.com/rigaya/NVEnc/releases/download/") {
                return Err("Unexpected NVEncC release URL.".into());
            }
            (url, hash)
        } else {
            let url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.7z";
            let hash = wait_cancel(&runtime, cancel, async {
                client
                    .get(format!("{url}.sha256"))
                    .send()
                    .await
                    .map_err(err)?
                    .error_for_status()
                    .map_err(err)?
                    .text()
                    .await
                    .map_err(err)
            })?
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
            (url.into(), hash)
        };
        if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("Missing SHA-256 digest.".into());
        }
        let temp = tempfile::Builder::new()
            .prefix("download-")
            .tempdir_in(&root)
            .map_err(err)?;
        let archive = temp.path().join("release.7z");
        let _ = tx.send(Event::Log(format!("Downloading {kind}...")));
        let mut response = wait_cancel(&runtime, cancel, async {
            client
                .get(url)
                .send()
                .await
                .map_err(err)?
                .error_for_status()
                .map_err(err)
        })?;
        let size = response.content_length().unwrap_or(0);
        let mut file = fs::File::create(&archive).map_err(err)?;
        let mut hash = Sha256::new();
        let mut count = 0u64;
        loop {
            let chunk = wait_cancel(&runtime, cancel, async {
                response.chunk().await.map_err(err)
            })?;
            let Some(chunk) = chunk else { break };
            count += chunk.len() as u64;
            if count > 400 * 1024 * 1024 {
                return Err("Download exceeds size limit.".into());
            }
            file.write_all(&chunk).map_err(err)?;
            hash.update(&chunk);
            if size > 0 {
                let _ = tx.send(Event::Progress((count * 100 / size).min(100) as f64));
            }
        }
        drop(file);
        let _ = tx.send(Event::Log(format!("Verifying and extracting {kind}...")));
        let _ = tx.send(Event::Progress(-1.));
        if format!("{:x}", hash.finalize()) != digest.to_ascii_lowercase()
            || (size > 0 && size != count)
        {
            return Err("Archive checksum or size mismatch.".into());
        }
        let zip = extractor()?;
        let listing = quiet(&mut Command::new(&zip))
            .args(["l", "-slt", "-sccUTF-8"])
            .arg(&archive)
            .output()
            .map_err(err)?;
        if !listing.status.success() {
            return Err("Cannot inspect archive.".into());
        }
        let listing = String::from_utf8_lossy(&listing.stdout);
        for line in listing
            .split_once("----------")
            .ok_or("Empty archive.")?
            .1
            .lines()
        {
            if line.starts_with("Symbolic Link = ") || line.starts_with("Hard Link = ") {
                return Err("Archive contains links.".into());
            }
            if let Some(p) = line.strip_prefix("Path = ") {
                let p = p.replace('\\', "/");
                if p.starts_with('/') || p.contains(':') || p.split('/').any(|s| s == "..") {
                    return Err("Invalid archive path.".into());
                }
            }
        }
        let unpack = temp.path().join("unpacked");
        let mut child = quiet(&mut Command::new(zip))
            .arg("x")
            .arg(&archive)
            .arg(format!("-o{}", unpack.display()))
            .args(["-y", "-bd"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(err)?;
        let status = loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Download cancelled.".into());
            }
            if let Some(status) = child.try_wait().map_err(err)? {
                break status;
            }
            thread::sleep(Duration::from_millis(100));
        };
        if !status.success() {
            return Err("Archive extraction failed.".into());
        }
        let name = if kind == "NVEncC" {
            "NVEncC64.exe"
        } else {
            "ffmpeg.exe"
        };
        let matches: Vec<_> = WalkDir::new(&unpack)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_type().is_file()
                    && e.file_name().to_string_lossy().eq_ignore_ascii_case(name)
            })
            .map(|e| e.path().strip_prefix(&unpack).unwrap().to_path_buf())
            .collect();
        if matches.len() != 1 {
            return Err(format!("Expected one {name}."));
        }
        let dest = root.join(format!("{kind}-{}", uuid::Uuid::new_v4()));
        fs::rename(unpack, &dest).map_err(err)?;
        let exe = dest.join(&matches[0]);
        if kind == "NVEncC" {
            tools.nvencc = exe.to_string_lossy().into_owned();
        } else {
            if !exe.with_file_name("ffprobe.exe").is_file() {
                return Err("ffprobe is missing.".into());
            }
            tools.ffmpeg = exe.to_string_lossy().into_owned();
            tools.ffprobe = exe
                .with_file_name("ffprobe.exe")
                .to_string_lossy()
                .into_owned();
        }
        write_json("tools.json", &tools)?;
        let _ = tx.send(Event::Tools(tools.clone()));
        let _ = tx.send(Event::Progress(100.));
    }
    Ok(tools)
}
pub fn frame_pair(
    tools: &Tools,
    source: &str,
    output_file: &str,
    source_time: f64,
    output_time: f64,
    dir: &Path,
) -> Result<(String, String)> {
    if source_time < 0. || output_time < 0. {
        return Err("Invalid frame time.".into());
    }
    let extract = |file: &str, time: f64| -> Result<String> {
        let path = dir.join(format!("{}.png", uuid::Uuid::new_v4()));
        let t = format!("{:.6}", (time - 0.0005).max(0.));
        let p = quiet(&mut Command::new(&tools.ffmpeg))
            .args([
                "-v",
                "error",
                "-nostdin",
                "-ss",
                &t,
                "-i",
                file,
                "-frames:v",
                "1",
                "-vf",
                "scale='min(1920,iw)':-2",
                "-threads",
                "1",
            ])
            .arg(&path)
            .output()
            .map_err(err)?;
        if !p.status.success() || !path.is_file() {
            return Err(String::from_utf8_lossy(&p.stderr).into_owned());
        }
        Ok(path.to_string_lossy().into_owned())
    };
    Ok((
        extract(source, source_time)?,
        extract(output_file, output_time)?,
    ))
}
pub struct SceneScan {
    pub zones: Vec<core::SceneZone>,
    pub detected: usize,
}

pub fn scenes(
    tools: &Tools,
    source: &str,
    threshold: f64,
    quality: f64,
    cancel: &AtomicBool,
) -> Result<SceneScan> {
    if !(1.0..=100.0).contains(&threshold) {
        return Err("Scene sensitivity must be between 1 and 100.".into());
    }
    let p = probe(&tools.ffprobe, source)?;
    let duration = p["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .ok_or("Missing duration.")?;
    let dir = tempfile::tempdir().map_err(err)?;
    let log = dir.path().join("cuts.log");
    let errors = dir.path().join("errors.log");
    let filter = format!(
        "scale=320:-2,scdet=threshold={threshold},metadata=mode=print:key=lavfi.scd.time:file=-"
    );
    let mut child = quiet(&mut Command::new(&tools.ffmpeg))
        .args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-i",
            source,
            "-vf",
            &filter,
            "-an",
            "-sn",
            "-f",
            "null",
            "-",
        ])
        .stdout(Stdio::from(fs::File::create(&log).map_err(err)?))
        .stderr(Stdio::from(fs::File::create(&errors).map_err(err)?))
        .spawn()
        .map_err(err)?;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Scan cancelled.".into());
        }
        if let Some(s) = child.try_wait().map_err(err)? {
            if !s.success() {
                return Err(fs::read_to_string(errors).unwrap_or_default());
            }
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    scene_zones(&fs::read_to_string(log).map_err(err)?, duration, quality)
}
fn scene_zones(log: &str, duration: f64, quality: f64) -> Result<SceneScan> {
    if !duration.is_finite() || duration <= 0. || !quality.is_finite() {
        return Err("Invalid duration.".into());
    }
    let mut cuts = vec![0.0];
    for line in log.lines() {
        if let Some(t) = line
            .strip_prefix("lavfi.scd.time=")
            .and_then(|v| v.trim().parse::<f64>().ok())
        {
            if t.is_finite() && t > *cuts.last().unwrap() && t < duration {
                cuts.push(t);
            }
        }
    }
    let detected = cuts.len();
    cuts.push(duration);
    if detected > 200 {
        // Keep isolated cuts and group closely spaced cuts into shared quality zones.
        let mut boundaries: Vec<_> = (1..detected)
            .map(|i| (cuts[i], (cuts[i] - cuts[i - 1]).min(cuts[i + 1] - cuts[i])))
            .collect();
        boundaries.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.total_cmp(&b.0)));
        boundaries.truncate(199);
        cuts = vec![0.];
        cuts.extend(boundaries.into_iter().map(|(time, _)| time));
        cuts.sort_by(f64::total_cmp);
        cuts.push(duration);
    }
    let zones = cuts
        .windows(2)
        .map(|w| core::SceneZone {
            start: w[0],
            end: w[1],
            quality,
        })
        .collect();
    Ok(SceneScan { zones, detected })
}

#[cfg(test)]
mod scene_tests {
    use super::scene_zones;

    #[test]
    fn groups_large_scans_without_losing_coverage() {
        let log = (1..1000)
            .map(|i| format!("lavfi.scd.time={i}\n"))
            .collect::<String>();
        let scan = scene_zones(&log, 1000., 18.).unwrap();
        assert_eq!(scan.detected, 1000);
        assert_eq!(scan.zones.len(), 200);
        assert_eq!(scan.zones[0].start, 0.);
        assert_eq!(scan.zones.last().unwrap().end, 1000.);
        assert!(scan.zones.windows(2).all(|z| z[0].end == z[1].start));
        assert!(scan.zones.iter().all(|z| z.end > z.start));
    }

    #[test]
    fn keeps_small_scans_and_ignores_invalid_cuts() {
        let scan = scene_zones(
            "lavfi.scd.time=2\nlavfi.scd.time=NaN\nlavfi.scd.time=2\nlavfi.scd.time=5\n",
            8.,
            20.,
        )
        .unwrap();
        assert_eq!(scan.detected, 3);
        assert_eq!(scan.zones.len(), 3);
        assert_eq!(scan.zones[1].start, 2.);
    }
}
pub fn preflight(tools: &Tools) -> String {
    let version = if Path::new(&tools.nvencc).is_file() {
        output(&tools.nvencc, &["--version"])
            .map(|p| String::from_utf8_lossy(&p.stdout).trim().to_string())
            .unwrap_or_else(|e| format!("Version check failed: {e}"))
    } else {
        "Not configured".into()
    };
    let mut locations = Vec::new();
    if let Some(parent) = Path::new(&tools.nvencc).parent() {
        locations.push(parent.to_path_buf());
    }
    if let Some(windows) = env::var_os("WINDIR") {
        locations.push(PathBuf::from(windows).join("System32"));
    }
    let dlls = ["NVEncNVSDKNGX.dll", "nvngx_vsr.dll"]
        .map(|name| {
            let found = locations.iter().any(|dir| dir.join(name).is_file());
            format!(
                "{name}: {}",
                if found {
                    "found"
                } else {
                    "not found in tool folder or System32"
                }
            )
        })
        .join("\n");
    format!(
        "NVEncC: {version}\n{dlls}\nDLL presence does not confirm VSR readiness. Run a short NGX VSR preview on a supported RTX GPU."
    )
}
pub fn gpu() -> Result<String> {
    let p = output(
        "nvidia-smi",
        &[
            "--query-gpu=name,driver_version,utilization.gpu,memory.used,memory.total,temperature.gpu",
            "--format=csv,noheader",
        ],
    )?;
    Ok(String::from_utf8_lossy(&p.stdout).trim().to_string())
}
pub fn compare_info(tools: &Tools, file: &str) -> Result<(f64, u64)> {
    let p = probe(&tools.ffprobe, file)?;
    let v = p["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|v| v["codec_type"] == "video"))
        .ok_or("No video stream.")?;
    let rate = v["avg_frame_rate"].as_str().unwrap_or("24/1");
    let (a, b) = rate.split_once('/').unwrap_or((rate, "1"));
    let fps = a.parse::<f64>().unwrap_or(24.) / b.parse::<f64>().unwrap_or(1.);
    let fps = if fps.is_finite() && fps > 0. {
        fps
    } else {
        24.
    };
    let duration = p["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(1.);
    let frames = v["nb_frames"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or((duration * fps).round() as u64)
        .max(1);
    Ok((fps, frames))
}
pub fn metrics(tools: &Tools, source: &str, target: &str, start: f64) -> Result<String> {
    let p = probe(&tools.ffprobe, target)?;
    let v = p["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|v| v["codec_type"] == "video"))
        .ok_or("No video stream.")?;
    let w = v["width"].as_u64().ok_or("Missing width.")?;
    let h = v["height"].as_u64().ok_or("Missing height.")?;
    let fps = v["avg_frame_rate"].as_str().ok_or("Missing frame rate.")?;
    let filter = format!(
        "[0:v]scale={w}:{h}:flags=lanczos,fps={fps},format=yuv420p10le,setsar=1,setpts=PTS-STARTPTS,split=2[a][b];[1:v]fps={fps},format=yuv420p10le,setsar=1,setpts=PTS-STARTPTS,split=2[c][d];[c][a]ssim=shortest=1[s];[d][b]psnr=shortest=1[p]"
    );
    let p = output(
        &tools.ffmpeg,
        &[
            "-hide_banner",
            "-nostdin",
            "-nostats",
            "-ss",
            &start.to_string(),
            "-i",
            source,
            "-i",
            target,
            "-filter_complex",
            &filter,
            "-map",
            "[s]",
            "-map",
            "[p]",
            "-t",
            "20",
            "-an",
            "-f",
            "null",
            "-",
        ],
    )?;
    let log = String::from_utf8_lossy(&p.stderr);
    let value = |key: &str| {
        log.lines()
            .rev()
            .find_map(|l| {
                l.split_once(key)
                    .map(|(_, v)| v.split_whitespace().next().unwrap_or("").to_string())
            })
            .unwrap_or_else(|| "unavailable".into())
    };
    Ok(format!(
        "SSIM {}  ·  PSNR {} dB  ·  first 20 seconds vs Lanczos reference",
        value("All:"),
        value("average:")
    ))
}
pub fn merge(
    tools: &Tools,
    jobs: &[Job],
    target: &str,
    normalize: bool,
    cancel: &AtomicBool,
) -> Result<String> {
    if jobs.len() < 2 {
        return Err("Select at least two completed exports.".into());
    }
    let target = Path::new(target);
    core::validate_target(target)?;
    let files: Vec<String> = jobs
        .iter()
        .map(|j| {
            j.result
                .clone()
                .ok_or_else(|| "Missing export.".to_string())
        })
        .collect::<Result<_>>()?;
    let probes: Vec<_> = files
        .iter()
        .map(|p| probe(&tools.ffprobe, p))
        .collect::<Result<_>>()?;
    let videos: Vec<_> = probes
        .iter()
        .map(|p| {
            p["streams"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["codec_type"] == "video"))
                .ok_or_else(|| "Missing video stream.".to_string())
        })
        .collect::<Result<_>>()?;
    let temp = target.with_file_name(format!(
        ".{}.partial.{}",
        uuid::Uuid::new_v4(),
        target.extension().unwrap().to_string_lossy()
    ));
    let dir = tempfile::tempdir().map_err(err)?;
    let mut cmd = Command::new(&tools.ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-n"]);
    if !normalize {
        let signature = |v: &Value| {
            let keys = [
                "codec_type",
                "codec_name",
                "profile",
                "width",
                "height",
                "pix_fmt",
                "time_base",
                "r_frame_rate",
                "sample_rate",
                "channels",
                "channel_layout",
                "extradata_hash",
                "color_range",
                "color_space",
                "color_transfer",
                "color_primaries",
            ];
            v["streams"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| keys.iter().map(|k| s[*k].clone()).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        if probes
            .iter()
            .skip(1)
            .any(|p| signature(p) != signature(&probes[0]))
        {
            return Err("Streams differ. Choose SDR normalization or use matching exports.".into());
        }
        let list = dir.path().join("inputs.txt");
        let contents: String = files
            .iter()
            .map(|p| format!("file '{}'\n", p.replace('\\', "/").replace('\'', "'\\''")))
            .collect();
        fs::write(&list, contents).map_err(err)?;
        cmd.args(["-f", "concat", "-safe", "0", "-i"])
            .arg(list)
            .args(["-map", "0", "-c", "copy"]);
    } else {
        if videos.iter().any(|v| {
            ["smpte2084", "arib-std-b67"].contains(&v["color_transfer"].as_str().unwrap_or(""))
        }) {
            return Err("HDR requires stream copy.".into());
        }
        let w = videos[0]["width"].as_u64().ok_or("Missing width.")?;
        let h = videos[0]["height"].as_u64().ok_or("Missing height.")?;
        let fps = videos[0]["avg_frame_rate"]
            .as_str()
            .ok_or("Missing frame rate.")?;
        if w % 2 != 0 || h % 2 != 0 || w == 0 || h == 0 {
            return Err("Invalid output dimensions.".into());
        }
        for file in &files {
            cmd.arg("-i").arg(file);
        }
        let mut filters = Vec::new();
        for (i, p) in probes.iter().enumerate() {
            let duration = p["format"]["duration"]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|d| d.is_finite() && *d > 0.)
                .ok_or("Missing duration.")?;
            filters.push(format!("[{i}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},format=yuv420p,setpts=PTS-STARTPTS[v{i}]"));
            let audio = p["streams"]
                .as_array()
                .is_some_and(|s| s.iter().any(|v| v["codec_type"] == "audio"));
            filters.push(if audio { format!("[{i}:a:0]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,asetpts=PTS-STARTPTS,apad,atrim=duration={duration}[a{i}]") }
                else { format!("anullsrc=r=48000:cl=stereo,atrim=duration={duration},asetpts=PTS-STARTPTS[a{i}]") });
        }
        let inputs: String = (0..files.len()).map(|i| format!("[v{i}][a{i}]")).collect();
        filters.push(format!("{inputs}concat=n={}:v=1:a=1[v][a]", files.len()));
        cmd.args([
            "-filter_complex",
            &filters.join(";"),
            "-map",
            "[v]",
            "-map",
            "[a]",
            "-c:v",
            "libx264",
            "-crf",
            "16",
            "-c:a",
            "aac",
            "-b:a",
            "256k",
        ]);
    }
    let log = dir.path().join("merge.log");
    let mut child = quiet(&mut cmd)
        .arg(&temp)
        .stdout(Stdio::null())
        .stderr(Stdio::from(fs::File::create(&log).map_err(err)?))
        .spawn()
        .map_err(err)?;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&temp);
            return Err("Merge cancelled.".into());
        }
        if let Some(s) = child.try_wait().map_err(err)? {
            if !s.success() {
                let _ = fs::remove_file(&temp);
                return Err(fs::read_to_string(log).unwrap_or_default());
            }
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    if let Err(e) = core::publish(&temp, target) {
        let _ = fs::remove_file(&temp);
        return Err(e);
    }
    Ok(target.to_string_lossy().into_owned())
}
