use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    #[serde(default)]
    pub auto_mask: u32,
    #[serde(default = "default_scene_threshold")]
    pub scene_threshold: f64,
    pub width: u32,
    pub height: u32,
    pub algorithm: String,
    pub quality: u32,
    pub strength: f64,
    pub codec: String,
    pub cq: f64,
    pub maxrate: u32,
    pub audio: String,
    pub preserve: bool,
    pub preview: bool,
    pub start: f64,
    pub length: f64,
    pub aspect: String,
    pub preset: String,
    pub rate_mode: String,
    pub bitrate: u32,
    pub multipass: String,
    pub aq: bool,
    pub temporal_aq: bool,
    pub lookahead: u32,
    pub gop: u32,
    pub depth: u32,
    pub audio_bitrate: u32,
    pub subtitles: bool,
    pub chapters: bool,
    #[serde(default)]
    pub deinterlace: String,
    #[serde(default)]
    pub denoise: f64,
    #[serde(default = "default_denoise_mode")]
    pub denoise_mode: String,
    #[serde(default)]
    pub deband: u32,
    #[serde(default)]
    pub scenes: Vec<SceneZone>,
    #[serde(default)]
    pub scene_source: Option<String>,
}

fn default_scene_threshold() -> f64 {
    10.
}

fn default_denoise_mode() -> String {
    "fast".into()
}

pub const AUTO_VSR: u32 = 1 << 0;
pub const AUTO_STRENGTH: u32 = 1 << 1;
pub const AUTO_CQ: u32 = 1 << 2;
pub const AUTO_DEINT: u32 = 1 << 3;
pub const AUTO_DENOISE: u32 = 1 << 4;
pub const AUTO_DEBAND: u32 = 1 << 5;
pub const AUTO_SCENES: u32 = 1 << 6;
pub const AUTO_ALL: u32 = (1 << 7) - 1;

/// Fit a source inside the requested bounds, keeping encoder dimensions even.
pub fn fit_dimensions(
    width: u32,
    height: u32,
    source_width: u32,
    source_height: u32,
) -> (u32, u32) {
    if source_width == 0 || source_height == 0 {
        return (width, height);
    }
    let scale = (width as f64 / source_width as f64).min(height as f64 / source_height as f64);
    let even = |n: f64| ((n.floor() as u32) / 2 * 2).max(2);
    (
        even(source_width as f64 * scale),
        even(source_height as f64 * scale),
    )
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneZone {
    pub start: f64,
    pub end: f64,
    pub quality: f64,
}

pub(crate) fn args(source: &str, target: &str, o: &Options) -> Result<Vec<String>> {
    args_decode(source, target, o, false)
}

pub(crate) fn args_decode(
    source: &str,
    target: &str,
    o: &Options,
    hardware_decode: bool,
) -> Result<Vec<String>> {
    if !(2..=8192).contains(&o.width)
        || !(2..=8192).contains(&o.height)
        || o.width % 2 != 0
        || o.height % 2 != 0
    {
        return Err("Dimensions must be even and between 2 and 8192.".into());
    }
    if !["ngx-vsr", "lanczos", "npp_linear"].contains(&o.algorithm.as_str())
        || !["hevc", "av1"].contains(&o.codec.as_str())
        || !(1..=4).contains(&o.quality)
        || !(0.0..=1.0).contains(&o.strength)
        || !(0.0..=if o.codec == "av1" { 63.0 } else { 51.0 }).contains(&o.cq)
        || !["fit", "stretch"].contains(&o.aspect.as_str())
        || !["P1", "P2", "P3", "P4", "P5", "P6", "P7"].contains(&o.preset.as_str())
        || !["quality", "vbr", "cbr"].contains(&o.rate_mode.as_str())
        || !["none", "2pass-quarter", "2pass-full"].contains(&o.multipass.as_str())
        || ![8, 10].contains(&o.depth)
        || o.lookahead > 32
        || o.gop > 10000
        || (o.rate_mode != "quality" && o.bitrate == 0)
        || (o.audio == "aac" && !(32..=1024).contains(&o.audio_bitrate))
        || !["", "off", "auto", "tff", "bff"].contains(&o.deinterlace.as_str())
        || !(0.0..=10.0).contains(&o.denoise)
        || o.deband > 31
        || !["fast", "high"].contains(&o.denoise_mode.as_str())
        || o.scenes.len() > 200
        || !(1.0..=100.0).contains(&o.scene_threshold)
    {
        return Err("Invalid video settings.".into());
    }
    let resize = if o.algorithm == "ngx-vsr" {
        format!(
            "algo=ngx-vsr,vsr-quality={},vsr-strength={}",
            o.quality, o.strength
        )
    } else {
        format!("algo={}", o.algorithm)
    };
    let mut resolution = format!("{}x{}", o.width, o.height);
    if o.aspect == "fit" {
        resolution.push_str(",preserve_aspect_ratio=decrease");
    }
    let mut a = vec![
        if hardware_decode { "--avhw" } else { "--avsw" }.into(),
        "-i".into(),
        source.into(),
        "--output-res".into(),
        resolution,
        "--vpp-resize".into(),
        resize,
        "-c".into(),
        o.codec.clone(),
        "--preset".into(),
        o.preset.clone(),
    ];
    if o.codec == "hevc" {
        a.extend([
            "--profile".into(),
            if o.depth == 10 { "main10" } else { "main" }.into(),
        ]);
    }
    a.extend(["--output-depth".into(), o.depth.to_string()]);
    match o.rate_mode.as_str() {
        "quality" => a.extend([
            "--vbr".into(),
            "0".into(),
            "--vbr-quality".into(),
            o.cq.to_string(),
        ]),
        "vbr" => a.extend(["--vbr".into(), o.bitrate.to_string()]),
        _ => a.extend(["--cbr".into(), o.bitrate.to_string()]),
    }
    if o.maxrate > 0 && o.rate_mode != "cbr" {
        a.extend(["--max-bitrate".into(), o.maxrate.to_string()]);
    }
    if o.multipass != "none" {
        a.extend(["--multipass".into(), o.multipass.clone()]);
    }
    if o.aq {
        a.push("--aq".into());
    }
    if o.temporal_aq {
        a.push("--aq-temporal".into());
    }
    if !o.deinterlace.is_empty() && o.deinterlace != "off" {
        a.extend([
            "--vpp-bwdif".into(),
            format!("mode=frame,order={}", o.deinterlace),
        ]);
    }
    if o.denoise > 0.0 {
        if o.denoise_mode == "high" {
            a.extend([
                "--vpp-nlmeans".into(),
                format!("sigma={:.1}", (o.denoise * 2.0).clamp(0.5, 20.0)),
            ]);
        } else {
            a.extend([
                "--vpp-hqdn3d".into(),
                format!(
                    "luma_spatial={},chroma_spatial={},luma_temporal={},chroma_temporal={}",
                    o.denoise,
                    o.denoise * 0.75,
                    o.denoise * 1.5,
                    o.denoise * 1.125
                ),
            ]);
        }
    }
    if o.deband > 0 {
        a.extend(["--vpp-deband".into(), format!("thre={}", o.deband)]);
    }
    // Scene zones change encoder quality. Preview seeking uses a different time origin.
    if !o.preview && !o.scenes.is_empty() {
        if o.rate_mode != "quality" {
            return Err("Scene quality zones require Quality VBR.".into());
        }
        let mut previous_end = 0.0;
        for z in &o.scenes {
            let max = if o.codec == "av1" { 63.0 } else { 51.0 };
            if !z.start.is_finite()
                || !z.end.is_finite()
                || !z.quality.is_finite()
                || z.start < previous_end
                || z.end <= z.start
                || !(0.0..=max).contains(&z.quality)
            {
                return Err("Invalid or overlapping scene quality zones.".into());
            }
            a.extend([
                "--dynamic-rc".into(),
                format!(
                    "start-time={:.6},end-time={:.6},qvbr={}",
                    z.start, z.end, z.quality
                ),
            ]);
            previous_end = z.end;
        }
    }
    if o.lookahead > 0 {
        a.extend(["--lookahead".into(), o.lookahead.to_string()]);
    }
    if o.gop > 0 {
        a.extend(["--gop-len".into(), o.gop.to_string()]);
    }
    if o.audio == "copy" {
        a.push("--audio-copy".into());
    } else {
        a.extend([
            "--audio-codec".into(),
            "aac".into(),
            "--audio-bitrate".into(),
            o.audio_bitrate.to_string(),
        ]);
    }
    if o.subtitles {
        a.push("--sub-copy".into());
    }
    if o.chapters {
        a.push("--chapter-copy".into());
    }
    if o.preserve {
        a.extend(
            [
                "--colorprim",
                "auto",
                "--transfer",
                "auto",
                "--colormatrix",
                "auto",
                "--colorrange",
                "auto",
                "--chromaloc",
                "auto",
                "--max-cll",
                "copy",
                "--master-display",
                "copy",
            ]
            .map(String::from),
        );
    }
    if o.preview {
        if !o.start.is_finite() || !o.length.is_finite() || o.start < 0.0 || o.length <= 0.0 {
            return Err("Invalid preview range.".into());
        }
        a.extend([
            "--seek".into(),
            o.start.to_string(),
            "--seekto".into(),
            (o.start + o.length).to_string(),
        ]);
    }
    a.extend(["-o".into(), target.into()]);
    Ok(a)
}
pub(crate) fn quote(s: &str) -> String {
    if !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '"') {
        return s.into();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in s.chars() {
        if c == '\\' {
            slashes += 1;
            continue;
        }
        if c == '"' {
            out.push_str(&"\\".repeat(slashes * 2 + 1));
        } else {
            out.push_str(&"\\".repeat(slashes));
        }
        slashes = 0;
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_landscape_and_portrait_sources_inside_bounds() {
        assert_eq!(fit_dimensions(3840, 2160, 1920, 1080), (3840, 2160));
        assert_eq!(fit_dimensions(3840, 2160, 1440, 1080), (2880, 2160));
        assert_eq!(fit_dimensions(1920, 1080, 1080, 1920), (606, 1080));
        assert_eq!(fit_dimensions(1920, 1080, 0, 0), (1920, 1080));
    }

    #[test]
    fn command_preserves_paths_as_single_arguments() {
        let options = crate::services::default_options();
        let a = args(
            r"C:\Videos\one clip.mp4",
            r"D:\Exports\one clip.mkv",
            &options,
        )
        .unwrap();
        assert!(a.windows(2).any(|p| p == ["-i", r"C:\Videos\one clip.mp4"]));
        assert!(
            a.windows(2)
                .any(|p| p == ["-o", r"D:\Exports\one clip.mkv"])
        );
        assert!(a.iter().any(|p| p.starts_with("algo=ngx-vsr,")));
        assert_eq!(quote("a b"), "\"a b\"");
    }

    #[test]
    fn rejects_invalid_dimensions_and_overlapping_scenes() {
        let mut options = crate::services::default_options();
        options.width = 1919;
        assert!(args("in", "out.mkv", &options).is_err());
        options.width = 1920;
        options.scenes = vec![
            SceneZone {
                start: 0.,
                end: 4.,
                quality: 18.,
            },
            SceneZone {
                start: 3.,
                end: 6.,
                quality: 19.,
            },
        ];
        assert!(args("in", "out.mkv", &options).is_err());
    }

    #[test]
    fn preview_uses_seek_range_and_ignores_scene_zones() {
        let mut options = crate::services::default_options();
        options.preview = true;
        options.start = 10.;
        options.length = 20.;
        options.scenes = vec![SceneZone {
            start: 0.,
            end: 4.,
            quality: 18.,
        }];
        let a = args("in", "out.mkv", &options).unwrap();
        assert!(a.windows(2).any(|p| p == ["--seek", "10"]));
        assert!(a.windows(2).any(|p| p == ["--seekto", "30"]));
        assert!(!a.iter().any(|p| p == "--dynamic-rc"));
    }
}

pub const CONTENT_PRESETS: [(&str, &str, &str); 4] = [
    ("anime", "Anime", "Crisp lines: light deband, no denoise, lower CQ."),
    ("film", "Film", "Light noise reduction and deband for live action."),
    ("old", "Old / DVD", "Stronger denoise and deband with automatic deinterlace."),
    ("screen", "Screen capture", "Clean text: no filters and faster encoding."),
];

/// Fill options for a built-in content preset. Returns the preset label.
pub fn apply_content_preset(o: &mut Options, key: &str) -> &'static str {
    let mut label = "";
    o.auto_mask = 0;
    o.rate_mode = "quality".into();
    o.aq = true;
    o.temporal_aq = true;
    o.algorithm = "ngx-vsr".into();
    match key {
        "anime" => {
            label = "Anime";
            o.denoise = 0.0;
            o.deband = 12;
            o.deinterlace = "off".into();
            o.cq = 16.0;
            o.preset = "P5".into();
            o.lookahead = 8;
        }
        "film" => {
            label = "Film";
            o.denoise = 0.5;
            o.deband = 3;
            o.cq = 18.0;
            o.preset = "P5".into();
            o.lookahead = 8;
        }
        "old" => {
            label = "Old / DVD";
            o.denoise = 1.5;
            o.deband = 16;
            o.deinterlace = "auto".into();
            o.cq = 20.0;
            o.preset = "P5".into();
            o.lookahead = 8;
        }
        "screen" => {
            label = "Screen capture";
            o.denoise = 0.0;
            o.deband = 0;
            o.deinterlace = "off".into();
            o.cq = 18.0;
            o.preset = "P4".into();
            o.lookahead = 4;
        }
        _ => {}
    }
    label
}

/// Pick a free output path: name.ext, name (2).ext, name (3).ext and so on.
pub fn free_target(target: &Path) -> PathBuf {
    if !target.exists() {
        return target.to_path_buf();
    }
    let stem = target.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = target
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = target.parent().unwrap_or(Path::new(""));
    (2..10000)
        .map(|n| parent.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or_else(|| target.to_path_buf())
}

pub(crate) fn validate_target(target: &Path) -> Result<()> {
    if target.exists() {
        return Err("Output already exists. Choose a new filename.".into());
    }
    if !target
        .extension()
        .and_then(|x| x.to_str())
        .map(|x| ["mkv", "mp4"].contains(&x.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
    {
        return Err("Output must be MKV or MP4.".into());
    }
    if !target.parent().map(|p| p.is_dir()).unwrap_or(false) {
        return Err("Output directory does not exist.".into());
    }
    Ok(())
}
#[cfg(windows)]
pub(crate) fn publish(temp: &Path, target: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let a: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let b: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileW(a.as_ptr(), b.as_ptr()) } == 0 {
        return Err(err(std::io::Error::last_os_error()));
    }
    Ok(())
}
#[cfg(not(windows))]
pub(crate) fn publish(temp: &Path, target: &Path) -> Result<()> {
    std::fs::hard_link(temp, target).map_err(err)?;
    std::fs::remove_file(temp).map_err(err)
}
