use std::{
    env, fs, io::{Read, Write}, path::{Path, PathBuf}, process::{Child, Command, Stdio},
    sync::{atomic::{AtomicBool, Ordering}, Mutex}, thread, time::Duration,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, State};
use walkdir::WalkDir;

type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String { e.to_string() }
fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)] {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

#[derive(Default)]
pub struct Runtime {
    child: Mutex<Option<Child>>,
    cancelled: AtomicBool,
    download_cancel: AtomicBool,
    downloading: AtomicBool,
    closing: AtomicBool,
    benchmarking: AtomicBool,
    benchmark_cancel: AtomicBool,
    records: Mutex<()>,
}
pub fn on_close(app: &AppHandle, api: &tauri::CloseRequestApi) {
    let state = app.state::<Runtime>();
    let mut child = state.child.lock().unwrap();
    let downloading = state.downloading.load(Ordering::SeqCst);
    let benchmarking = state.benchmarking.load(Ordering::SeqCst);
    if child.is_some() || downloading || benchmarking {
        api.prevent_close();
        state.closing.store(true, Ordering::SeqCst);
        state.download_cancel.store(true, Ordering::SeqCst);
        state.benchmark_cancel.store(true, Ordering::SeqCst);
        state.cancelled.store(true, Ordering::SeqCst);
        if let Some(p) = child.as_mut() { let _ = p.kill(); }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tools { pub nvencc: String, pub ffmpeg: String, pub ffprobe: String }

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub width: u32, pub height: u32, pub algorithm: String, pub quality: u32,
    pub strength: f64, pub codec: String, pub cq: f64, pub maxrate: u32,
    pub audio: String, pub preserve: bool, pub preview: bool, pub start: f64, pub length: f64,
    pub aspect: String, pub preset: String, pub rate_mode: String, pub bitrate: u32,
    pub multipass: String, pub aq: bool, pub temporal_aq: bool, pub lookahead: u32,
    pub gop: u32, pub depth: u32, pub audio_bitrate: u32, pub subtitles: bool, pub chapters: bool,
    #[serde(default)]
    pub deinterlace: String,
    #[serde(default)]
    pub denoise: f64,
    #[serde(default)]
    pub deband: u32,
    #[serde(default)]
    pub scenes: Vec<SceneZone>,
    #[serde(default)]
    pub scene_source: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneZone { pub start: f64, pub end: f64, pub quality: f64 }

fn local_root() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("VSR Studio")
}
fn find_tool(name: &str) -> String {
    let mut dirs = vec![local_root().join("tools")];
    if let Ok(exe) = env::current_exe() {
        if let Some(p) = exe.parent() { dirs.push(p.to_path_buf()); dirs.push(p.join("tools")); }
    }
    if let Some(path) = env::var_os("PATH") { dirs.extend(env::split_paths(&path)); }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
fn config_file() -> PathBuf { local_root().join("tools.json") }

#[tauri::command]
pub fn load_tools() -> Tools {
    if let Ok(bytes) = fs::read(config_file()) {
        if let Ok(mut t) = serde_json::from_slice::<Tools>(&bytes) {
            for (path, name) in [(&mut t.nvencc, "NVEncC64.exe"), (&mut t.ffmpeg, "ffmpeg.exe"), (&mut t.ffprobe, "ffprobe.exe")] {
                if !Path::new(path).is_file() { *path = find_tool(name); }
            }
            return t;
        }
    }
    Tools { nvencc: find_tool("NVEncC64.exe"), ffmpeg: find_tool("ffmpeg.exe"), ffprobe: find_tool("ffprobe.exe") }
}
#[tauri::command]
pub fn save_tools(tools: Tools) -> Result<()> {
    fs::create_dir_all(local_root()).map_err(err)?;
    fs::write(config_file(), serde_json::to_vec_pretty(&tools).map_err(err)?).map_err(err)
}
fn output(exe: &str, args: &[&str]) -> Result<std::process::Output> {
    quiet(&mut Command::new(exe)).args(args).output().map_err(err)
}
#[tauri::command]
pub async fn check_tools(tools: Tools) -> Result<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut lines = Vec::new();
        if Path::new(&tools.nvencc).is_file() {
            for flag in ["--version", "--check-device", "--check-hw"] {
                match output(&tools.nvencc, &[flag]) {
                    Ok(p) => lines.push(format!("{flag}\n{}{}", String::from_utf8_lossy(&p.stdout), String::from_utf8_lossy(&p.stderr))),
                    Err(e) => lines.push(format!("{flag}: {e}")),
                }
            }
            let folder = Path::new(&tools.nvencc).parent().unwrap_or(Path::new("."));
            for dll in ["NVEncNVSDKNGX.dll", "nvngx_vsr.dll"] {
                let found = WalkDir::new(folder).max_depth(4).into_iter().filter_map(|e| e.ok())
                    .any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(dll));
                lines.push(format!("{dll}: {}", if found { "found" } else { "not found near NVEncC" }));
            }
        } else { lines.push("Configure or download NVEncC first.".into()); }
        match output("nvidia-smi", &["--query-gpu=name,driver_version", "--format=csv,noheader"]) {
            Ok(p) => lines.push(format!("GPU / driver\n{}", String::from_utf8_lossy(&p.stdout))),
            Err(_) => lines.push("nvidia-smi unavailable. Check your NVIDIA driver.".into()),
        }
        lines.push("Test a short preview to confirm VSR initialization.".into());
        Ok(lines.join("\n\n"))
    }).await.map_err(err)?
}

#[tauri::command]
pub async fn scan_folder(folder: String) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        if !Path::new(&folder).is_dir() { return Err("Folder not found".into()); }
        Ok(WalkDir::new(folder).follow_links(false).into_iter().filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file() && is_video(e.path()))
            .map(|e| e.path().to_string_lossy().into_owned()).collect())
    }).await.map_err(err)?
}
fn is_video(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| ["mp4","mkv","mov","webm"].contains(&e.to_ascii_lowercase().as_str())).unwrap_or(false)
}
#[tauri::command]
pub async fn probe_video(exe: String, source: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = output(&exe, &["-v","error","-show_streams","-show_format","-of","json",&source])?;
        if !p.status.success() { return Err(String::from_utf8_lossy(&p.stderr).into_owned()); }
        serde_json::from_slice(&p.stdout).map_err(err)
    }).await.map_err(err)?
}

fn args(source: &str, target: &str, o: &Options) -> Result<Vec<String>> {
    if !(2..=16384).contains(&o.width) || !(2..=16384).contains(&o.height) || o.width % 2 != 0 || o.height % 2 != 0 {
        return Err("Dimensions must be even and between 2 and 16384.".into());
    }
    if !["ngx-vsr","lanczos","npp_linear"].contains(&o.algorithm.as_str()) ||
        !["hevc","av1"].contains(&o.codec.as_str()) || !(1..=4).contains(&o.quality) ||
        !(0.0..=1.0).contains(&o.strength) || !(0.0..=if o.codec == "av1" { 63.0 } else { 51.0 }).contains(&o.cq) ||
        !["fit","stretch"].contains(&o.aspect.as_str()) ||
        !["P1","P2","P3","P4","P5","P6","P7"].contains(&o.preset.as_str()) ||
        !["quality","vbr","cbr"].contains(&o.rate_mode.as_str()) ||
        !["none","2pass-quarter","2pass-full"].contains(&o.multipass.as_str()) ||
        ![8,10].contains(&o.depth) || o.lookahead > 32 || o.gop > 10000 ||
        (o.rate_mode != "quality" && o.bitrate == 0) ||
        (o.audio == "aac" && !(32..=1024).contains(&o.audio_bitrate)) ||
        !["","off","auto","tff","bff"].contains(&o.deinterlace.as_str()) ||
        !(0.0..=10.0).contains(&o.denoise) || o.deband > 31 || o.scenes.len() > 200 {
        return Err("Invalid video settings.".into());
    }
    let resize = if o.algorithm == "ngx-vsr" {
        format!("algo=ngx-vsr,vsr-quality={},vsr-strength={}", o.quality, o.strength)
    } else { format!("algo={}", o.algorithm) };
    let mut resolution = format!("{}x{}",o.width,o.height);
    if o.aspect == "fit" { resolution.push_str(",preserve_aspect_ratio=decrease"); }
    let mut a = vec!["--avsw".into(),"-i".into(),source.into(),"--output-res".into(),
        resolution,"--vpp-resize".into(),resize,"-c".into(),o.codec.clone(),
        "--preset".into(),o.preset.clone()];
    if o.codec == "hevc" { a.extend(["--profile".into(),if o.depth == 10 { "main10" } else { "main" }.into()]); }
    a.extend(["--output-depth".into(),o.depth.to_string()]);
    match o.rate_mode.as_str() {
        "quality" => a.extend(["--vbr".into(),"0".into(),"--vbr-quality".into(),o.cq.to_string()]),
        "vbr" => a.extend(["--vbr".into(),o.bitrate.to_string()]),
        _ => a.extend(["--cbr".into(),o.bitrate.to_string()]),
    }
    if o.maxrate > 0 && o.rate_mode != "cbr" { a.extend(["--max-bitrate".into(),o.maxrate.to_string()]); }
    if o.multipass != "none" { a.extend(["--multipass".into(),o.multipass.clone()]); }
    if o.aq { a.push("--aq".into()); }
    if o.temporal_aq { a.push("--aq-temporal".into()); }
    if !o.deinterlace.is_empty() && o.deinterlace != "off" {
        let deint = if o.deinterlace == "auto" { "interlaced" } else { "all" };
        a.extend(["--vpp-bwdif".into(), format!("mode=frame,order={},deint={deint}", o.deinterlace)]);
    }
    if o.denoise > 0.0 {
        a.extend(["--vpp-hqdn3d".into(), format!("luma_spatial={},chroma_spatial={},luma_temporal={},chroma_temporal={}",
            o.denoise, o.denoise * 0.75, o.denoise * 1.5, o.denoise * 1.125)]);
    }
    if o.deband > 0 { a.extend(["--vpp-deband".into(), format!("thre={}", o.deband)]); }
    // Scene zones change encoder quality. Preview seeking uses a different time origin.
    if !o.preview && !o.scenes.is_empty() {
        if o.rate_mode != "quality" { return Err("Scene quality zones require Quality VBR.".into()); }
        let mut previous_end = 0.0;
        for z in &o.scenes {
            let max = if o.codec == "av1" { 63.0 } else { 51.0 };
            if !z.start.is_finite() || !z.end.is_finite() || !z.quality.is_finite() ||
                z.start < previous_end || z.end <= z.start || !(0.0..=max).contains(&z.quality) {
                return Err("Invalid or overlapping scene quality zones.".into());
            }
            a.extend(["--dynamic-rc".into(), format!("start-time={:.6},end-time={:.6},qvbr={}",z.start,z.end,z.quality)]);
            previous_end = z.end;
        }
    }
    if o.lookahead > 0 { a.extend(["--lookahead".into(),o.lookahead.to_string()]); }
    if o.gop > 0 { a.extend(["--gop-len".into(),o.gop.to_string()]); }
    if o.audio == "copy" { a.push("--audio-copy".into()); }
    else { a.extend(["--audio-codec".into(),"aac".into(),"--audio-bitrate".into(),o.audio_bitrate.to_string()]); }
    if o.subtitles { a.push("--sub-copy".into()); }
    if o.chapters { a.push("--chapter-copy".into()); }
    if o.preserve { a.extend(["--colorprim","auto","--transfer","auto","--colormatrix","auto",
        "--colorrange","auto","--chromaloc","auto","--max-cll","copy","--master-display","copy"].map(String::from)); }
    if o.preview {
        if !o.start.is_finite() || !o.length.is_finite() || o.start < 0.0 || o.length <= 0.0 { return Err("Invalid preview range.".into()); }
        a.extend(["--seek".into(),o.start.to_string(),"--seekto".into(),(o.start+o.length).to_string()]);
    }
    a.extend(["-o".into(),target.into()]);
    Ok(a)
}
fn quote(s: &str) -> String {
    if !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '"') { return s.into(); }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in s.chars() {
        if c == '\\' { slashes += 1; continue; }
        if c == '"' { out.push_str(&"\\".repeat(slashes*2+1)); }
        else { out.push_str(&"\\".repeat(slashes)); }
        slashes = 0; out.push(c);
    }
    out.push_str(&"\\".repeat(slashes*2)); out.push('"'); out
}
#[tauri::command]
pub fn build_command(exe: String, source: String, target: String, options: Options) -> Result<String> {
    let mut a = vec![exe]; a.extend(args(&source, &target, &options)?);
    Ok(a.iter().map(|s| quote(s)).collect::<Vec<_>>().join(" "))
}
fn validate_target(target: &Path) -> Result<()> {
    if target.exists() { return Err("Output already exists. Choose a new filename.".into()); }
    if !target.extension().and_then(|x| x.to_str()).map(|x| ["mkv","mp4"].contains(&x.to_ascii_lowercase().as_str())).unwrap_or(false) {
        return Err("Output must be MKV or MP4.".into());
    }
    if !target.parent().map(|p| p.is_dir()).unwrap_or(false) { return Err("Output directory does not exist.".into()); }
    Ok(())
}
#[cfg(windows)]
fn publish(temp: &Path, target: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let a: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let b: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileW(a.as_ptr(), b.as_ptr()) } == 0 { return Err(err(std::io::Error::last_os_error())); }
    Ok(())
}
#[cfg(not(windows))]
fn publish(temp: &Path, target: &Path) -> Result<()> {
    fs::hard_link(temp, target).map_err(err)?; fs::remove_file(temp).map_err(err)
}
fn read_log<R: Read + Send + 'static>(mut stream: R, app: AppHandle) {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => { let _ = app.emit("encode-log", String::from_utf8_lossy(&buf[..n]).into_owned()); }
            }
        }
    });
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Finished { success: bool, cancelled: bool, target: String, error: String }
#[tauri::command]
pub fn start_encode(app: AppHandle, state: State<'_, Runtime>, exe: String, source: String, target: String, options: Options) -> Result<String> {
    let target_path = PathBuf::from(&target);
    validate_target(&target_path)?;
    if !Path::new(&exe).is_file() || !Path::new(&source).is_file() { return Err("Executable or source file not found.".into()); }
    let mut guard = state.child.lock().map_err(err)?;
    if state.benchmarking.load(Ordering::SeqCst) { return Err("A benchmark is running.".into()); }
    if guard.is_some() { return Err("An encode is already running.".into()); }
    let temp = target_path.with_file_name(format!(".{}.partial.{}", uuid::Uuid::new_v4(), target_path.extension().unwrap().to_string_lossy()));
    let a = args(&source, &temp.to_string_lossy(), &options)?;
    let mut cmd = Command::new(&exe);
    let mut child = quiet(&mut cmd).args(&a).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(err)?;
    if let Some(s) = child.stdout.take() { read_log(s, app.clone()); }
    if let Some(s) = child.stderr.take() { read_log(s, app.clone()); }
    state.cancelled.store(false, Ordering::SeqCst);
    *guard = Some(child);
    drop(guard);
    let command = std::iter::once(exe).chain(a).map(|s| quote(&s)).collect::<Vec<_>>().join(" ");
    let _ = app.emit("encode-log", format!("{command}\n"));
    thread::spawn(move || {
        let state = app.state::<Runtime>();
        let status = loop {
            let mut guard = state.child.lock().unwrap();
            match guard.as_mut().unwrap().try_wait() {
                Ok(Some(s)) => { *guard = None; break Ok(s.success()); }
                Ok(None) => (),
                Err(e) => { *guard = None; break Err(err(e)); }
            }
            drop(guard);
            thread::sleep(Duration::from_millis(100));
        };
        let cancelled = state.cancelled.load(Ordering::SeqCst);
        let mut error = String::new();
        let success = if !cancelled && matches!(status, Ok(true)) {
            match publish(&temp, &target_path) { Ok(()) => true, Err(e) => { error = e; false } }
        } else { error = status.err().unwrap_or_else(|| "NVEncC exited unsuccessfully. Check the log.".into()); false };
        if !success { let _ = fs::remove_file(&temp); }
        let entry = HistoryEntry { id: uuid::Uuid::new_v4().to_string(), source, target: target.clone(),
            options, timestamp: now(), status: if success { "Done" } else if cancelled { "Cancelled" } else { "Failed" }.into() };
        if let Err(e) = record_history(&state, entry) { let _ = app.emit("encode-log", format!("History: {e}\n")); }
        let _ = app.emit("history-updated", ());
        let _ = app.emit("encode-finished", Finished { success, cancelled, target, error });
        if state.closing.load(Ordering::SeqCst) && !state.downloading.load(Ordering::SeqCst) &&
            !state.benchmarking.load(Ordering::SeqCst) { app.exit(0); }
    });
    Ok(command)
}
#[tauri::command]
pub fn cancel_encode(state: State<'_, Runtime>) -> Result<()> {
    state.cancelled.store(true, Ordering::SeqCst);
    if let Some(child) = state.child.lock().map_err(err)?.as_mut() { child.kill().map_err(err)?; }
    Ok(())
}
fn rate(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/')?;
    let value = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
    if value.is_finite() && value > 0.0 { Some(value) } else { None }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareInfo { fps: f64, frames: u64, duration: f64, source_fps: f64, width: u64, height: u64 }
fn probe_json(exe: &str, file: &str) -> Result<Value> {
    let p = output(exe, &["-v","error","-show_streams","-show_format","-of","json",file])?;
    if !p.status.success() { return Err(String::from_utf8_lossy(&p.stderr).into_owned()); }
    serde_json::from_slice(&p.stdout).map_err(err)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}
#[derive(Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    id: String, source: String, target: String, options: Options, timestamp: u64, status: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Preset { name: String, options: Options }
fn read_list<T: serde::de::DeserializeOwned>(name: &str) -> Result<Vec<T>> {
    let path = local_root().join(name);
    if !path.exists() { return Ok(Vec::new()); }
    serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)
}
fn write_list<T: Serialize>(name: &str, list: &[T]) -> Result<()> {
    fs::create_dir_all(local_root()).map_err(err)?;
    let path = local_root().join(name);
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&temp, serde_json::to_vec_pretty(list).map_err(err)?).map_err(err)?;
    if let Err(e) = fs::rename(&temp, &path) { let _ = fs::remove_file(temp); return Err(err(e)); }
    Ok(())
}
fn record_history(state: &Runtime, entry: HistoryEntry) -> Result<()> {
    let _lock = state.records.lock().map_err(err)?;
    let mut list: Vec<HistoryEntry> = read_list("history.json")?;
    list.insert(0, entry); list.truncate(100);
    write_list("history.json", &list)
}
#[tauri::command]
pub fn load_history(state: State<'_, Runtime>) -> Result<Vec<HistoryEntry>> {
    let _lock = state.records.lock().map_err(err)?;
    read_list("history.json")
}
#[tauri::command]
pub fn clear_history(state: State<'_, Runtime>) -> Result<()> {
    let _lock = state.records.lock().map_err(err)?;
    write_list::<HistoryEntry>("history.json", &[])
}
fn validate_preset(p: &Preset) -> Result<()> {
    if p.name.trim().is_empty() || p.name.len() > 80 { return Err("Preset name must be 1–80 characters.".into()); }
    args("input", "output.mkv", &p.options)?;
    Ok(())
}
#[tauri::command]
pub fn load_presets(state: State<'_, Runtime>) -> Result<Vec<Preset>> {
    let _lock = state.records.lock().map_err(err)?;
    read_list("presets.json")
}
#[tauri::command]
pub fn save_preset(state: State<'_, Runtime>, mut preset: Preset) -> Result<Vec<Preset>> {
    preset.options.preview = false;
    validate_preset(&preset)?;
    let _lock = state.records.lock().map_err(err)?;
    let mut list: Vec<Preset> = read_list("presets.json")?;
    if list.iter().any(|p| p.name.eq_ignore_ascii_case(&preset.name)) {
        return Err("A preset with this name already exists. Delete it before replacing it.".into());
    }
    list.push(preset);
    write_list("presets.json", &list)?;
    Ok(list)
}
#[tauri::command]
pub fn delete_preset(state: State<'_, Runtime>, name: String) -> Result<Vec<Preset>> {
    let _lock = state.records.lock().map_err(err)?;
    let mut list: Vec<Preset> = read_list("presets.json")?;
    list.retain(|p| p.name != name);
    write_list("presets.json", &list)?;
    Ok(list)
}
#[tauri::command]
pub fn import_preset(state: State<'_, Runtime>, path: String) -> Result<Vec<Preset>> {
    let meta = fs::metadata(&path).map_err(err)?;
    if meta.len() > 65536 { return Err("Preset file is too large.".into()); }
    let preset: Preset = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    save_preset(state, preset)
}
#[tauri::command]
pub fn export_preset(preset: Preset, path: String) -> Result<()> {
    validate_preset(&preset)?;
    fs::write(path, serde_json::to_vec_pretty(&preset).map_err(err)?).map_err(err)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    name: String, driver: String, utilization: Option<f64>, memory_used: Option<f64>,
    memory_total: Option<f64>, temperature: Option<f64>, power: Option<f64>, power_limit: Option<f64>,
}
#[tauri::command]
pub async fn gpu_stats() -> Result<Vec<Gpu>> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = output("nvidia-smi", &["--query-gpu=name,driver_version,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,power.limit",
            "--format=csv,noheader,nounits"])?;
        if !p.status.success() { return Err(String::from_utf8_lossy(&p.stderr).into_owned()); }
        let text = String::from_utf8_lossy(&p.stdout);
        let mut gpus = Vec::new();
        for line in text.lines() {
            let fields: Vec<_> = line.split(',').map(str::trim).collect();
            if fields.len() < 8 { continue; }
            let num = |i: usize| fields[i].parse::<f64>().ok();
            gpus.push(Gpu { name:fields[0].into(), driver:fields[1].into(), utilization:num(2),
                memory_used:num(3), memory_total:num(4), temperature:num(5), power:num(6), power_limit:num(7) });
        }
        if gpus.is_empty() { return Err("No NVIDIA GPU telemetry available.".into()); }
        Ok(gpus)
    }).await.map_err(err)?
}
#[derive(Serialize)]
pub struct Recommendation { options: Options, reason: String, duration: f64, audio_kbps: f64 }
#[tauri::command]
pub async fn recommend_settings(ffprobe: String, source: String, mut options: Options) -> Result<Recommendation> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = probe_json(&ffprobe, &source)?;
        let video = video_stream(&data)?;
        let height = video["height"].as_u64().unwrap_or(0);
        let width = video["width"].as_u64().unwrap_or(0);
        if height == 0 || width == 0 { return Err("Source dimensions unavailable.".into()); }
        let duration = data["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
        let audio_kbps: f64 = data["streams"].as_array().into_iter().flatten()
            .filter(|s| s["codec_type"] == "audio").map(|s|
                s["bit_rate"].as_str().and_then(|v| v.parse::<f64>().ok()).map(|v| v / 1000.0).unwrap_or(192.0)).sum();
        let gpu = output("nvidia-smi", &["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
            .ok().filter(|p| p.status.success()).map(|p| String::from_utf8_lossy(&p.stdout).lines().next().unwrap_or("").to_string())
            .unwrap_or_default();
        let memory = gpu.rsplit(',').next().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
        let fps = stream_rate(video).unwrap_or(30.0);
        let target = if height <= 540 { (1920,1080) } else if height <= 720 { (2560,1440) } else { (3840,2160) };
        options.width = target.0; options.height = target.1; options.aspect = "fit".into();
        options.codec = "hevc".into(); options.depth = 10;
        options.preset = if (memory > 0 && memory < 8192) || fps > 60.0 { "P4" }
            else if memory >= 12288 { "P6" } else { "P5" }.into();
        options.rate_mode = "quality".into(); options.cq = 18.0; options.maxrate = 0;
        options.aq = true; options.lookahead = 16;
        options.preview = false;
        let reason = format!("Source {width}×{height} at {fps:.2} fps. GPU: {}. Uses HEVC 10-bit, {}, spatial AQ and quality VBR 18 with aspect preservation. This is a starting point; benchmark before a long export.",
            if gpu.is_empty() { "unavailable" } else { &gpu }, options.preset);
        Ok(Recommendation { options, duration, audio_kbps, reason })
    }).await.map_err(err)?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkResult {
    quality: u32, elapsed: f64, fps: Option<f64>, realtime: f64, bytes: u64,
}
#[derive(Clone, Serialize)]
struct BenchmarkProgress { current: u32, total: u32, quality: u32 }
fn benchmark(app: &AppHandle, exe: &str, ffprobe: &str, source: &str, mut options: Options, seconds: f64)
    -> Result<Vec<BenchmarkResult>> {
    if !Path::new(exe).is_file() || !Path::new(source).is_file() {
        return Err("Configure NVEncC and select a source video.".into());
    }
    if !(5.0..=30.0).contains(&seconds) { return Err("Benchmark duration must be 5–30 seconds.".into()); }
    let state = app.state::<Runtime>();
    let temp = tempfile::tempdir().map_err(err)?;
    options.preview = true; options.length = seconds; options.algorithm = "ngx-vsr".into();
    let mut results = Vec::new();
    for quality in 1..=4 {
        if state.benchmark_cancel.load(Ordering::SeqCst) { return Err("Benchmark cancelled.".into()); }
        let _ = app.emit("benchmark-progress", BenchmarkProgress { current:quality, total:4, quality });
        options.quality = quality;
        let target = temp.path().join(format!("quality-{quality}.mkv"));
        let a = args(source, &target.to_string_lossy(), &options)?;
        let log = temp.path().join("benchmark.log");
        let file = fs::File::create(&log).map_err(err)?;
        let stderr = file.try_clone().map_err(err)?;
        let mut cmd = Command::new(exe);
        let start = std::time::Instant::now();
        let mut child = quiet(&mut cmd).args(a).stdout(Stdio::from(file)).stderr(Stdio::from(stderr)).spawn().map_err(err)?;
        let status = loop {
            if state.benchmark_cancel.load(Ordering::SeqCst) {
                let _ = child.kill(); let _ = child.wait(); return Err("Benchmark cancelled.".into());
            }
            if let Some(s) = child.try_wait().map_err(err)? { break s; }
            thread::sleep(Duration::from_millis(100));
        };
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        if !status.success() {
            let text = fs::read_to_string(log).unwrap_or_default();
            return Err(format!("NVEncC benchmark failed at VSR level {quality}. {}", text.chars().rev().take(1200).collect::<String>().chars().rev().collect::<String>()));
        }
        let bytes = fs::metadata(&target).map_err(err)?.len();
        let mut actual_duration = seconds;
        let mut fps = None;
        if !ffprobe.is_empty() {
            if let Ok(data) = probe_json(ffprobe, &target.to_string_lossy()) {
                if let Ok(v) = video_stream(&data) {
                    actual_duration = v["duration"].as_str().or_else(|| data["format"]["duration"].as_str())
                        .and_then(|s| s.parse::<f64>().ok()).unwrap_or(seconds);
                    if let Some(rate) = stream_rate(v) {
                        let frames = v["nb_frames"].as_str().and_then(|s| s.parse::<f64>().ok())
                            .unwrap_or(actual_duration * rate);
                        fps = Some(frames / elapsed);
                    }
                }
            }
        }
        results.push(BenchmarkResult { quality, elapsed, fps, realtime:actual_duration / elapsed, bytes });
        let _ = fs::remove_file(target);
    }
    Ok(results)
}
#[tauri::command]
pub async fn run_benchmark(app: AppHandle, exe: String, ffprobe: String, source: String,
                           options: Options, seconds: f64) -> Result<Vec<BenchmarkResult>> {
    {
        let state = app.state::<Runtime>();
        let child = state.child.lock().map_err(err)?;
        if child.is_some() || state.benchmarking.swap(true, Ordering::SeqCst) {
            return Err("An export or benchmark is already running.".into());
        }
        state.benchmark_cancel.store(false, Ordering::SeqCst);
    }
    let task_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move ||
        benchmark(&task_app, &exe, &ffprobe, &source, options, seconds)).await.map_err(err);
    let state = app.state::<Runtime>();
    state.benchmarking.store(false, Ordering::SeqCst);
    if state.closing.load(Ordering::SeqCst) && !state.downloading.load(Ordering::SeqCst) &&
        state.child.lock().unwrap().is_none() { app.exit(0); }
    result?
}
#[tauri::command]
pub fn cancel_benchmark(state: State<'_, Runtime>) { state.benchmark_cancel.store(true, Ordering::SeqCst); }

// Run local FFmpeg analysis under the same exclusive, cancellable lock as benchmarks.
async fn analysis_task<T: Send + 'static, F: FnOnce(&Runtime) -> Result<T> + Send + 'static>(
    app: AppHandle, work: F) -> Result<T> {
    {
        let state = app.state::<Runtime>();
        let child = state.child.lock().map_err(err)?;
        if child.is_some() || state.benchmarking.swap(true, Ordering::SeqCst) {
            return Err("An export or analysis is already running.".into());
        }
        state.benchmark_cancel.store(false, Ordering::SeqCst);
    }
    let task_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || work(&task_app.state::<Runtime>()))
        .await.map_err(err);
    let state = app.state::<Runtime>();
    state.benchmarking.store(false, Ordering::SeqCst);
    if state.closing.load(Ordering::SeqCst) && !state.downloading.load(Ordering::SeqCst) &&
        state.child.lock().unwrap().is_none() { app.exit(0); }
    result?
}

fn analysis_process(state: &Runtime, cmd: &mut Command, dir: &Path) -> Result<(String, String)> {
    let stdout = dir.join("stdout.log");
    let stderr = dir.join("stderr.log");
    let out = fs::File::create(&stdout).map_err(err)?;
    let errfile = fs::File::create(&stderr).map_err(err)?;
    let mut child = quiet(cmd).stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(errfile))
        .spawn().map_err(err)?;
    let status = loop {
        if state.benchmark_cancel.load(Ordering::SeqCst) {
            let _ = child.kill(); let _ = child.wait(); return Err("Analysis cancelled.".into());
        }
        if let Some(s) = child.try_wait().map_err(err)? { break s; }
        thread::sleep(Duration::from_millis(100));
    };
    let errors = fs::read_to_string(stderr).unwrap_or_default();
    if !status.success() {
        return Err(format!("FFmpeg failed. {}", errors.chars().rev().take(1600).collect::<String>().chars().rev().collect::<String>()));
    }
    Ok((fs::read_to_string(stdout).map_err(err)?, errors))
}

#[derive(Serialize)]
pub struct SceneScan { duration: f64, zones: Vec<SceneZone> }

fn scene_zones(log: &str, duration: f64, quality: f64) -> Result<Vec<SceneZone>> {
    if !duration.is_finite() || duration <= 0.0 || !quality.is_finite() {
        return Err("Invalid duration or quality.".into());
    }
    let mut cuts = vec![0.0];
    for line in log.lines() {
        if let Some(t) = line.strip_prefix("lavfi.scd.time=").and_then(|v| v.trim().parse::<f64>().ok()) {
            if t.is_finite() && t > *cuts.last().unwrap() && t < duration { cuts.push(t); }
        }
    }
    if cuts.len() > 200 { return Err("More than 200 scenes detected. Increase the threshold and scan again.".into()); }
    cuts.push(duration);
    Ok(cuts.windows(2).map(|w| SceneZone { start:w[0], end:w[1], quality }).collect())
}

#[tauri::command]
pub async fn detect_scenes(app: AppHandle, ffmpeg: String, ffprobe: String, source: String,
                           threshold: f64, quality: f64) -> Result<SceneScan> {
    if !(1.0..=100.0).contains(&threshold) || !(0.0..=63.0).contains(&quality) {
        return Err("Invalid scene threshold or quality.".into());
    }
    analysis_task(app, move |state| {
        let data = probe_json(&ffprobe, &source)?;
        let duration = data["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok())
            .or_else(|| video_stream(&data).ok()?.get("duration")?.as_str()?.parse().ok())
            .ok_or("Source duration is unavailable.")?;
        let dir = tempfile::tempdir().map_err(err)?;
        let filter = format!("scale=320:-2,scdet=threshold={threshold},metadata=mode=print:key=lavfi.scd.time:file=-");
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-hide_banner","-nostdin","-v","error","-i",&source,"-vf",&filter,"-an","-sn","-f","null","-"]);
        let (log, _) = analysis_process(state, &mut cmd, dir.path())?;
        Ok(SceneScan { duration, zones: scene_zones(&log, duration, quality)? })
    }).await
}

#[derive(Serialize)]
pub struct Metrics { ssim: String, psnr: String, frames: String }
fn metric_value(log: &str, marker: &str) -> Option<String> {
    log.lines().rev().find_map(|l| l.split_once(marker)
        .map(|(_, v)| v.split_whitespace().next().unwrap_or("").to_string()))
}
#[tauri::command]
pub async fn quality_metrics(app: AppHandle, ffmpeg: String, ffprobe: String, source: String,
                             output_file: String, start: f64, seconds: u32) -> Result<Metrics> {
    if !start.is_finite() || start < 0.0 || !(1..=120).contains(&seconds) { return Err("Invalid metric range.".into()); }
    analysis_task(app, move |state| {
        let data = probe_json(&ffprobe, &output_file)?;
        let v = video_stream(&data)?;
        let w = v["width"].as_u64().ok_or("Missing output width.")?;
        let h = v["height"].as_u64().ok_or("Missing output height.")?;
        let fps = stream_rate(v).ok_or("Missing output frame rate.")?;
        if w == 0 || h == 0 || w > 16384 || h > 16384 || !fps.is_finite() || fps <= 0.0 {
            return Err("Invalid output video metadata.".into());
        }
        let filter = format!("[0:v]scale={w}:{h}:flags=lanczos,fps={fps},format=yuv420p10le,setsar=1,setpts=PTS-STARTPTS,split=2[a][b];[1:v]fps={fps},format=yuv420p10le,setsar=1,setpts=PTS-STARTPTS,split=2[c][d];[c][a]ssim=shortest=1[s];[d][b]psnr=shortest=1[p]");
        let dir = tempfile::tempdir().map_err(err)?;
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-hide_banner","-nostdin","-nostats","-ss",&start.to_string(),"-i",&source,
            "-i",&output_file,"-filter_complex",&filter,"-map","[s]","-map","[p]",
            "-t",&seconds.to_string(),"-an","-f","null","-"]);
        let (_, log) = analysis_process(state, &mut cmd, dir.path())?;
        Ok(Metrics { ssim: metric_value(&log,"All:").ok_or("SSIM result unavailable.")?,
            psnr: metric_value(&log,"average:").ok_or("PSNR result unavailable.")?,
            frames: metric_value(&log,"frame=").unwrap_or_default() })
    }).await
}

#[tauri::command]
pub async fn comparison_playback(app: AppHandle, ffmpeg: String, source: String, output_file: String,
                                 source_time: f64, output_time: f64) -> Result<String> {
    if !source_time.is_finite() || !output_time.is_finite() || source_time < 0.0 || output_time < 0.0 {
        return Err("Invalid playback position.".into());
    }
    analysis_task(app, move |state| {
        let dir = tempfile::tempdir().map_err(err)?;
        let path = dir.path().join("comparison.mp4");
        let filter = "[0:v]scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2,setsar=1,setpts=PTS-STARTPTS[a];[1:v]scale=640:360:force_original_aspect_ratio=decrease,pad=640:360:(ow-iw)/2:(oh-ih)/2,setsar=1,setpts=PTS-STARTPTS[b];[a][b]hstack=inputs=2:shortest=1[v]";
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-hide_banner","-nostdin","-v","error","-y","-ss",&source_time.to_string(),"-i",&source,
            "-ss",&output_time.to_string(),"-i",&output_file,"-filter_complex",&filter,"-map","[v]",
            "-t","10","-an","-c:v","libx264","-preset","veryfast","-pix_fmt","yuv420p","-movflags","+faststart"]);
        cmd.arg(&path);
        analysis_process(state, &mut cmd, dir.path())?;
        let bytes = fs::read(path).map_err(err)?;
        Ok(format!("data:video/mp4;base64,{}", STANDARD.encode(bytes)))
    }).await
}

fn merge_probe(ffprobe: &str, file: &str) -> Result<Value> {
    let p = output(ffprobe, &["-v","error","-show_streams","-show_format","-show_data_hash","sha256","-of","json",file])?;
    if !p.status.success() { return Err(String::from_utf8_lossy(&p.stderr).into_owned()); }
    serde_json::from_slice(&p.stdout).map_err(err)
}

fn stream_signature(data: &Value) -> Vec<Value> {
    let keys = ["codec_type","codec_name","profile","width","height","pix_fmt","time_base",
        "r_frame_rate","sample_rate","channels","channel_layout","extradata_hash",
        "color_range","color_space","color_transfer","color_primaries"];
    data["streams"].as_array().into_iter().flatten().map(|s|
        Value::Array(keys.iter().map(|k| s[*k].clone()).collect())).collect()
}

fn concat_line(path: &str) -> String {
    format!("file '{}'\n", path.replace('\\', "/").replace('\'', "'\\''"))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MergeProgress { percent: f64 }

#[tauri::command]
pub async fn merge_exports(app: AppHandle, ffmpeg: String, ffprobe: String, files: Vec<String>,
                           target: String, mode: String) -> Result<String> {
    if files.len() < 2 || files.len() > 50 || !["copy","normalize"].contains(&mode.as_str()) {
        return Err("Select 2–50 completed exports and a merge mode.".into());
    }
    let target_path = PathBuf::from(&target);
    validate_target(&target_path)?;
    if files.iter().any(|p| !Path::new(p).is_file()) { return Err("A selected export is missing.".into()); }
    let task_app = app.clone();
    analysis_task(app, move |state| {
        let probes: Vec<Value> = files.iter().map(|p| merge_probe(&ffprobe, p)).collect::<Result<_>>()?;
        let videos: Vec<&Value> = probes.iter().map(video_stream).collect::<Result<_>>()?;
        let duration = probes.iter().filter_map(|p| p["format"]["duration"].as_str()?.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.0).sum::<f64>();
        let dir = tempfile::tempdir().map_err(err)?;
        let temp = target_path.with_file_name(format!(".{}.partial.{}", uuid::Uuid::new_v4(),
            target_path.extension().unwrap().to_string_lossy()));
        let mut cmd = Command::new(&ffmpeg);
        cmd.args(["-hide_banner","-nostdin","-v","error","-n","-progress","pipe:1"]);
        if mode == "copy" {
            let signature = stream_signature(&probes[0]);
            if probes.iter().skip(1).any(|p| stream_signature(p) != signature) {
                return Err("Streams differ. Choose Normalize for SDR exports, or export matching codecs, dimensions, frame rates and audio tracks.".into());
            }
            let list = dir.path().join("inputs.txt");
            let contents: String = files.iter().map(|p| concat_line(p)).collect();
            fs::write(&list, contents).map_err(err)?;
            cmd.args(["-f","concat","-safe","0","-i"]).arg(list).args(["-map","0","-c","copy"]);
        } else {
            if videos.iter().any(|v| ["smpte2084","arib-std-b67"].contains(&v["color_transfer"].as_str().unwrap_or("")) ||
                v["side_data_list"].as_array().map(|l| l.iter().any(|s| s["side_data_type"].as_str()
                    .unwrap_or("").to_ascii_lowercase().contains("dovi"))).unwrap_or(false)) {
                return Err("Normalize uses SDR 8-bit output. Use stream copy for HDR or Dolby Vision exports.".into());
            }
            let w = videos[0]["width"].as_u64().ok_or("Missing width.")?;
            let h = videos[0]["height"].as_u64().ok_or("Missing height.")?;
            if w < 2 || h < 2 || w > 16384 || h > 16384 || w % 2 != 0 || h % 2 != 0 {
                return Err("The first export must have even dimensions.".into());
            }
            let fps = stream_rate(videos[0]).filter(|n| n.is_finite() && *n > 0.0 && *n <= 240.0)
                .ok_or("Missing frame rate.")?;
            for file in &files { cmd.arg("-i").arg(file); }
            let mut filters = Vec::new();
            for (i, p) in probes.iter().enumerate() {
                let seconds = p["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok())
                    .filter(|n| n.is_finite() && *n > 0.0).ok_or("Missing input duration.")?;
                filters.push(format!("[{i}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={fps},format=yuv420p,setpts=PTS-STARTPTS[v{i}]"));
                let audio = p["streams"].as_array().map(|s| s.iter().any(|v| v["codec_type"] == "audio")).unwrap_or(false);
                filters.push(if audio {
                    format!("[{i}:a:0]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,asetpts=PTS-STARTPTS,apad,atrim=duration={seconds}[a{i}]")
                } else {
                    format!("anullsrc=r=48000:cl=stereo,atrim=duration={seconds},asetpts=PTS-STARTPTS[a{i}]")
                });
            }
            let inputs: String = (0..files.len()).map(|i| format!("[v{i}][a{i}]")).collect();
            filters.push(format!("{inputs}concat=n={}:v=1:a=1[v][a]", files.len()));
            cmd.args(["-filter_complex",&filters.join(";"),"-map","[v]","-map","[a]",
                "-c:v","libx264","-crf","16","-preset","medium","-c:a","aac","-b:a","256k"]);
        }
        cmd.arg(&temp);
        let stdout = dir.path().join("progress.log");
        let stderr = dir.path().join("error.log");
        cmd.stdin(Stdio::null()).stdout(Stdio::from(fs::File::create(&stdout).map_err(err)?))
            .stderr(Stdio::from(fs::File::create(&stderr).map_err(err)?));
        let mut child = quiet(&mut cmd).spawn().map_err(err)?;
        let status = loop {
            if state.benchmark_cancel.load(Ordering::SeqCst) {
                let _ = child.kill(); let _ = child.wait();
                let _ = fs::remove_file(&temp); return Err("Merge cancelled.".into());
            }
            if duration > 0.0 {
                if let Ok(log) = fs::read_to_string(&stdout) {
                    if let Some(us) = log.lines().rev().find_map(|l| l.strip_prefix("out_time_us=")?.parse::<f64>().ok()) {
                        let _ = task_app.emit("merge-progress", MergeProgress { percent:(us / 1_000_000.0 / duration * 100.0).clamp(0.0,99.0) });
                    }
                }
            }
            if let Some(s) = child.try_wait().map_err(err)? { break s; }
            thread::sleep(Duration::from_millis(300));
        };
        if !status.success() {
            let detail = fs::read_to_string(stderr).unwrap_or_default();
            let _ = fs::remove_file(&temp);
            return Err(format!("FFmpeg merge failed. {detail}"));
        }
        if let Err(e) = publish(&temp, &target_path) { let _ = fs::remove_file(&temp); return Err(e); }
        let _ = task_app.emit("merge-progress", MergeProgress { percent:100.0 });
        Ok(target)
    }).await
}

#[tauri::command]
pub fn cancel_merge(state: State<'_, Runtime>) { state.benchmark_cancel.store(true, Ordering::SeqCst); }
fn video_stream(v: &Value) -> Result<&Value> {
    v["streams"].as_array().and_then(|a| a.iter().find(|s| s["codec_type"] == "video"))
        .ok_or_else(|| "No video stream found.".into())
}
fn stream_rate(v: &Value) -> Option<f64> {
    rate(v["avg_frame_rate"].as_str().unwrap_or(""))
        .or_else(|| rate(v["r_frame_rate"].as_str().unwrap_or("")))
}
#[tauri::command]
pub async fn compare_info(ffprobe: String, source: String, output_file: String) -> Result<CompareInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        if !Path::new(&ffprobe).is_file() { return Err("Configure ffprobe for frame navigation.".into()); }
        let src = probe_json(&ffprobe, &source)?;
        let dst = probe_json(&ffprobe, &output_file)?;
        let s = video_stream(&src)?;
        let d = video_stream(&dst)?;
        let fps = stream_rate(d).ok_or("Output frame rate is unavailable.")?;
        let duration = d["duration"].as_str().or_else(|| dst["format"]["duration"].as_str())
            .and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        let frames = d["nb_frames"].as_str().and_then(|v| v.parse::<u64>().ok())
            .unwrap_or_else(|| (duration * fps).round() as u64).max(1);
        Ok(CompareInfo { fps, frames, duration, source_fps: stream_rate(s).unwrap_or(fps),
            width: d["width"].as_u64().unwrap_or(0), height: d["height"].as_u64().unwrap_or(0) })
    }).await.map_err(err)?
}
#[tauri::command]
pub async fn compare_frames(ffmpeg: String, source: String, output_file: String,
                            source_time: f64, output_time: f64, max_width: u32) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        if !source_time.is_finite() || !output_time.is_finite() || source_time < 0.0 || output_time < 0.0 ||
            ![0, 1920, 3840].contains(&max_width) { return Err("Invalid comparison position.".into()); }
        let extract = |file: String, time: f64| -> Result<String> {
            // A small backward bias avoids rounding just past a frame boundary.
            let t = format!("{:.6}", (time - 0.0005).max(0.0));
            let mut cmd = Command::new(&ffmpeg);
            quiet(&mut cmd).args(["-v","error","-ss",&t,"-i",&file,"-frames:v","1"]);
            if max_width > 0 {
                cmd.args(["-vf", &format!("scale='min({},iw)':-2", max_width)]);
            }
            let p = cmd.args(["-f","image2pipe","-vcodec","png","-threads","1","-"]).output().map_err(err)?;
            if !p.status.success() || p.stdout.is_empty() {
                return Err(format!("Frame extraction failed at {t}s. {}", String::from_utf8_lossy(&p.stderr)));
            }
            Ok(format!("data:image/png;base64,{}", STANDARD.encode(p.stdout)))
        };
        thread::scope(|scope| {
            let a = scope.spawn(|| extract(source, source_time));
            let b = scope.spawn(|| extract(output_file, output_time));
            Ok(vec![a.join().map_err(|_| "Source frame extraction failed.")??,
                    b.join().map_err(|_| "Output frame extraction failed.")??])
        })
    }).await.map_err(err)?
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Release { tag: String, url: String, digest: String, size: u64 }
fn release() -> Result<Release> {
    let client = reqwest::blocking::Client::builder().user_agent("VSR-Studio")
        .timeout(Duration::from_secs(900)).build().map_err(err)?;
    let data: Value = client.get("https://api.github.com/repos/rigaya/NVEnc/releases/latest")
        .send().map_err(err)?.error_for_status().map_err(err)?.json().map_err(err)?;
    let assets = data["assets"].as_array().ok_or("Release has no assets.")?;
    let matches: Vec<_> = assets.iter().filter(|a| {
        let n = a["name"].as_str().unwrap_or("");
        n.starts_with("NVEncC_") && n.ends_with("_x64.7z")
    }).collect();
    if matches.len() != 1 { return Err("No unique NVEncC x64 archive in the latest release.".into()); }
    let a = matches[0];
    let url = a["browser_download_url"].as_str().unwrap_or("");
    let digest = a["digest"].as_str().unwrap_or("").strip_prefix("sha256:").unwrap_or("");
    if !url.starts_with("https://github.com/rigaya/NVEnc/releases/download/") ||
        digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Release URL or SHA-256 digest is invalid.".into());
    }
    Ok(Release { tag: data["tag_name"].as_str().unwrap_or("release").into(),
        url: url.into(), digest: digest.to_ascii_lowercase(), size: a["size"].as_u64().unwrap_or(0) })
}
#[tauri::command]
pub async fn latest_release() -> Result<Release> {
    tauri::async_runtime::spawn_blocking(release).await.map_err(err)?
}
fn bundled_7zip(app: &AppHandle) -> Result<PathBuf> {
    let path = app.path().resource_dir().map_err(err)?.join("7zip").join("7z.exe");
    if path.is_file() { return Ok(path); }
    #[cfg(debug_assertions)] {
        let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/7zip/7z.exe");
        if dev.is_file() { return Ok(dev); }
    }
    Err("Bundled 7-Zip extractor is missing. Reinstall VSR Studio.".into())
}
fn safe_listing(exe: &Path, archive: &Path) -> Result<()> {
    let mut cmd = Command::new(exe);
    let p = quiet(&mut cmd).args(["l","-slt","-sccUTF-8"]).arg(archive).output().map_err(err)?;
    if !p.status.success() { return Err(String::from_utf8_lossy(&p.stderr).into_owned()); }
    let listing = String::from_utf8_lossy(&p.stdout);
    let members = listing.split_once("----------").ok_or("Archive has no entries.")?.1;
    for line in members.lines() {
        if line.starts_with("Symbolic Link = ") || line.starts_with("Hard Link = ") {
            return Err("Archive links are not allowed.".into());
        }
        if let Some(name) = line.strip_prefix("Path = ") {
            let n = name.replace('\\', "/");
            if n.starts_with('/') || n.contains(':') || n.split('/').any(|p| p == "..") {
                return Err("Unsafe archive path.".into());
            }
        }
    }
    Ok(())
}
fn download(app: &AppHandle) -> Result<String> {
    let r = release()?;
    let state = app.state::<Runtime>();
    let root = local_root().join("tools");
    fs::create_dir_all(&root).map_err(err)?;
    let temp = tempfile::Builder::new().prefix("nvencc-").tempdir_in(&root).map_err(err)?;
    let archive = temp.path().join("release.7z");
    let client = reqwest::blocking::Client::builder().user_agent("VSR-Studio")
        .timeout(Duration::from_secs(900)).build().map_err(err)?;
    let mut response = client.get(&r.url).send().map_err(err)?.error_for_status().map_err(err)?;
    let mut file = fs::File::create(&archive).map_err(err)?;
    let mut hash = Sha256::new();
    let mut count = 0u64;
    let mut buf = [0u8; 1024 * 1024];
    loop {
        if state.download_cancel.load(Ordering::SeqCst) { return Err("Download cancelled.".into()); }
        let n = response.read(&mut buf).map_err(err)?;
        if n == 0 { break; }
        count += n as u64;
        if count > r.size { return Err("Download exceeds expected size.".into()); }
        file.write_all(&buf[..n]).map_err(err)?;
        hash.update(&buf[..n]);
        let _ = app.emit("download-progress", (count as f64 * 100.0 / r.size.max(1) as f64) as i32);
    }
    drop(file);
    let digest = format!("{:x}", hash.finalize());
    if count != r.size || digest != r.digest { return Err("Release size or SHA-256 checksum mismatch.".into()); }
    let exe = bundled_7zip(app)?;
    safe_listing(&exe, &archive)?;
    let unpack = temp.path().join("unpacked");
    let _ = app.emit("download-progress", -1i32);
    let mut cmd = Command::new(exe);
    let mut child = quiet(&mut cmd).arg("x").arg(&archive)
        .arg(format!("-o{}", unpack.display())).args(["-y","-bd"])
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(err)?;
    loop {
        if state.download_cancel.load(Ordering::SeqCst) {
            let _ = child.kill(); let _ = child.wait(); return Err("Installation cancelled.".into());
        }
        if let Some(status) = child.try_wait().map_err(err)? {
            if !status.success() { return Err("7-Zip extraction failed.".into()); }
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let found: Vec<_> = WalkDir::new(&unpack).follow_links(false).into_iter().filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case("NVEncC64.exe"))
        .map(|e| e.path().to_path_buf()).collect();
    if found.len() != 1 { return Err("Archive must contain exactly one NVEncC64.exe.".into()); }
    let relative = found[0].strip_prefix(&unpack).map_err(err)?.to_path_buf();
    let tag: String = r.tag.chars().filter(|c| c.is_ascii_alphanumeric() || ".-_".contains(*c)).collect();
    let dest = root.join(format!("NVEncC-{}-{}", tag, uuid::Uuid::new_v4()));
    fs::rename(&unpack, &dest).map_err(err)?;
    Ok(dest.join(relative).to_string_lossy().into_owned())
}
#[tauri::command]
pub async fn download_nvencc(app: AppHandle) -> Result<String> {
    {
        let state = app.state::<Runtime>();
        if state.downloading.swap(true, Ordering::SeqCst) { return Err("A download is already running.".into()); }
        state.download_cancel.store(false, Ordering::SeqCst);
    }
    let task_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || download(&task_app)).await.map_err(err);
    app.state::<Runtime>().downloading.store(false, Ordering::SeqCst);
    if app.state::<Runtime>().closing.load(Ordering::SeqCst) &&
        app.state::<Runtime>().child.lock().unwrap().is_none() &&
        !app.state::<Runtime>().benchmarking.load(Ordering::SeqCst) { app.exit(0); }
    result?
}
#[tauri::command]
pub fn cancel_download(state: State<'_, Runtime>) { state.download_cancel.store(true, Ordering::SeqCst); }

#[tauri::command]
pub fn is_tool_setup() -> bool { env::args().any(|a| a == "--setup-tools") }

#[tauri::command]
pub fn finish_tool_setup(app: AppHandle) {
    if is_tool_setup() { app.exit(0); }
}

fn download_ffmpeg_bundle(app: &AppHandle) -> Result<(String, String)> {
    let state = app.state::<Runtime>();
    let client = reqwest::blocking::Client::builder().user_agent("VSR-Studio")
        .timeout(Duration::from_secs(900)).build().map_err(err)?;
    let base = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.7z";
    let checksum = client.get(format!("{base}.sha256")).send().map_err(err)?
        .error_for_status().map_err(err)?.text().map_err(err)?;
    let expected = checksum.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("FFmpeg checksum is invalid.".into());
    }
    let root = local_root().join("tools");
    fs::create_dir_all(&root).map_err(err)?;
    let temp = tempfile::Builder::new().prefix("ffmpeg-").tempdir_in(&root).map_err(err)?;
    let archive = temp.path().join("release.7z");
    let mut response = client.get(base).send().map_err(err)?.error_for_status().map_err(err)?;
    let size = response.content_length().unwrap_or(0);
    let mut file = fs::File::create(&archive).map_err(err)?;
    let mut hash = Sha256::new();
    let mut count = 0u64;
    let mut buf = [0u8; 1024 * 1024];
    loop {
        if state.download_cancel.load(Ordering::SeqCst) { return Err("Download cancelled.".into()); }
        let n = response.read(&mut buf).map_err(err)?;
        if n == 0 { break; }
        count += n as u64;
        if count > 300 * 1024 * 1024 { return Err("FFmpeg archive exceeds the download limit.".into()); }
        file.write_all(&buf[..n]).map_err(err)?;
        hash.update(&buf[..n]);
        let progress = if size > 0 { (count * 100 / size).min(100) as i32 } else { -1 };
        let _ = app.emit("download-progress", progress);
    }
    drop(file);
    if format!("{:x}", hash.finalize()) != expected || (size > 0 && count != size) {
        return Err("FFmpeg archive checksum or size mismatch. Try again.".into());
    }
    let exe = bundled_7zip(app)?;
    safe_listing(&exe, &archive)?;
    let unpack = temp.path().join("unpacked");
    let _ = app.emit("download-progress", -1i32);
    let mut cmd = Command::new(exe);
    let mut child = quiet(&mut cmd).arg("x").arg(&archive).arg(format!("-o{}", unpack.display()))
        .args(["-y","-bd"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(err)?;
    loop {
        if state.download_cancel.load(Ordering::SeqCst) {
            let _ = child.kill(); let _ = child.wait(); return Err("Installation cancelled.".into());
        }
        if let Some(status) = child.try_wait().map_err(err)? {
            if !status.success() { return Err("FFmpeg extraction failed.".into()); }
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let bins: Vec<_> = WalkDir::new(&unpack).follow_links(false).into_iter().filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file() && e.file_name().to_string_lossy().eq_ignore_ascii_case("ffmpeg.exe"))
        .map(|e| e.path().to_path_buf()).filter(|p| p.with_file_name("ffprobe.exe").is_file()).collect();
    if bins.len() != 1 { return Err("Expected one FFmpeg and ffprobe pair in the archive.".into()); }
    let relative = bins[0].strip_prefix(&unpack).map_err(err)?.to_path_buf();
    let dest = root.join(format!("FFmpeg-{}", uuid::Uuid::new_v4()));
    fs::rename(&unpack, &dest).map_err(err)?;
    let ffmpeg = dest.join(relative);
    Ok((ffmpeg.to_string_lossy().into_owned(), ffmpeg.with_file_name("ffprobe.exe").to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn download_ffmpeg(app: AppHandle) -> Result<(String, String)> {
    {
        let state = app.state::<Runtime>();
        if state.downloading.swap(true, Ordering::SeqCst) { return Err("A download is already running.".into()); }
        state.download_cancel.store(false, Ordering::SeqCst);
    }
    let task_app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || download_ffmpeg_bundle(&task_app)).await.map_err(err);
    let state = app.state::<Runtime>();
    state.downloading.store(false, Ordering::SeqCst);
    if state.closing.load(Ordering::SeqCst) && state.child.lock().unwrap().is_none() &&
        !state.benchmarking.load(Ordering::SeqCst) { app.exit(0); }
    result?
}

#[cfg(test)]
mod tests {
    use super::*;
    fn options() -> Options {
        Options { width:3840, height:2160, algorithm:"ngx-vsr".into(), quality:4, strength:1.0,
            codec:"hevc".into(), cq:23.0, maxrate:0, audio:"copy".into(), preserve:true,
            preview:false, start:0.0, length:20.0, aspect:"fit".into(), preset:"P4".into(),
            rate_mode:"quality".into(), bitrate:12000, multipass:"none".into(), aq:false,
            temporal_aq:false, lookahead:0, gop:0, depth:10, audio_bitrate:192, subtitles:false, chapters:false,
            deinterlace:"off".into(), denoise:0.0, deband:0, scenes:vec![], scene_source:None }
    }
    #[test] fn command_contains_vsr() {
        let a = args("input video.mp4", "out.mkv", &options()).unwrap();
        assert!(a.iter().any(|s| s == "algo=ngx-vsr,vsr-quality=4,vsr-strength=1"));
        assert!(a.iter().any(|s| s == "main10"));
    }
    #[test] fn rejects_odd_size() {
        let mut o = options(); o.width = 123;
        assert!(args("in", "out", &o).is_err());
    }
    #[test] fn quotes_paths() { assert_eq!(quote("a b"), "\"a b\""); }
    #[test] fn supports_advanced_rate_and_aspect() {
        let mut o = options(); o.aspect = "stretch".into(); o.rate_mode = "cbr".into();
        o.aq = true; o.audio = "aac".into(); o.subtitles = true;
        let a = args("in", "out.mp4", &o).unwrap();
        assert!(a.iter().any(|s| s == "3840x2160"));
        assert!(a.iter().any(|s| s == "--cbr"));
        assert!(a.iter().any(|s| s == "--audio-bitrate"));
        assert!(a.iter().any(|s| s == "--sub-copy"));
    }
    #[test] fn parses_fractional_frame_rates() {
        assert!((rate("24000/1001").unwrap() - 23.976).abs() < 0.001);
        assert!(rate("0/0").is_none());
    }
    #[test] fn validates_and_roundtrips_presets() {
        let preset = Preset { name: "Cinema".into(), options: options() };
        assert!(validate_preset(&preset).is_ok());
        let json = serde_json::to_vec(&preset).unwrap();
        let restored: Preset = serde_json::from_slice(&json).unwrap();
        assert_eq!(restored.name, "Cinema");
        assert_eq!(restored.options.width, 3840);
        let invalid = Preset { name: "".into(), options: options() };
        assert!(validate_preset(&invalid).is_err());
    }
    #[test] fn history_keeps_export_settings() {
        let entry = HistoryEntry { id: "test".into(), source: "in.mp4".into(),
            target: "out.mkv".into(), options: options(), timestamp: 123, status: "Done".into() };
        let json = serde_json::to_vec(&entry).unwrap();
        let restored: HistoryEntry = serde_json::from_slice(&json).unwrap();
        assert_eq!(restored.options.algorithm, "ngx-vsr");
        assert_eq!(restored.target, "out.mkv");
    }
    #[test] fn scene_detection_builds_ordered_zones() {
        let zones = scene_zones("frame:12\nlavfi.scd.time=0.5\nframe:24\nlavfi.scd.time=1.0\n", 2.0, 22.0).unwrap();
        assert_eq!(zones.len(), 3);
        assert_eq!((zones[1].start, zones[1].end), (0.5, 1.0));
        assert!(scene_zones("", f64::NAN, 22.0).is_err());
    }
    #[test] fn merge_paths_and_signatures() {
        assert_eq!(concat_line("C:\\Videos\\it's.mp4"), "file 'C:/Videos/it'\\''s.mp4'\n");
        let a = serde_json::json!({"streams":[{"codec_type":"video","codec_name":"hevc","width":1920}]});
        let b = serde_json::json!({"streams":[{"codec_type":"video","codec_name":"hevc","width":3840}]});
        assert_ne!(stream_signature(&a), stream_signature(&b));
    }
    #[test] fn quality_filters_and_scene_zones_are_validated() {
        let mut o = options();
        o.deinterlace = "auto".into(); o.denoise = 4.0; o.deband = 15;
        o.scenes = vec![SceneZone { start:0.0, end:2.0, quality:20.0 }];
        let a = args("in", "out", &o).unwrap();
        for flag in ["--vpp-bwdif", "--vpp-hqdn3d", "--vpp-deband", "--dynamic-rc"] {
            assert!(a.iter().any(|v| v == flag));
        }
        o.scenes.push(SceneZone { start:1.0, end:3.0, quality:20.0 });
        assert!(args("in", "out", &o).is_err());
    }
}
