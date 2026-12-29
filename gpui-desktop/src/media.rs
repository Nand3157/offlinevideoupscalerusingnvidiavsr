//! Native media metadata reader for VSR Studio.
//!
//! Reads MP4/MOV (ISO BMFF), Matroska/WebM (EBML) and AVI (RIFF) headers
//! directly in Rust. No external tool is used. The container layout follows
//! the public ISO/IEC 14496-12, RFC 8794 (Matroska), VP Codec, AV1 ISO Media
//! File Format and Microsoft AVI specifications. Format names and colour
//! labels follow ITU-T H.273 (same names that FFmpeg prints).

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Default)]
pub struct VideoInfo {
    pub codec: String,
    pub profile: String,
    pub pix_fmt: String,
    pub width: u32,
    pub height: u32,
    pub sar: (u32, u32),
    pub fps: f64,
    pub rate: (u32, u32),
    pub frames: u64,
    pub bitrate: u64,
    pub field_order: String,
    pub color_primaries: String,
    pub color_transfer: String,
    pub color_space: String,
    pub color_range: String,
    pub extradata_hash: String,
}

#[derive(Clone, Default)]
pub struct AudioInfo {
    pub codec: String,
    pub profile: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub channel_layout: String,
    pub extradata_hash: String,
}

#[derive(Clone, Default)]
pub struct MediaInfo {
    pub duration: f64,
    pub video: Option<VideoInfo>,
    pub audio: Vec<AudioInfo>,
}

impl MediaInfo {
    pub fn video(&self) -> Result<&VideoInfo> {
        self.video
            .as_ref()
            .ok_or_else(|| "No video stream.".to_string())
    }
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

fn ratio(num: u64, den: u64) -> (u32, u32) {
    if num == 0 || den == 0 {
        return (0, 1);
    }
    let g = gcd(num, den);
    let (n, d) = (num / g, den / g);
    if n <= u32::MAX as u64 && d <= u32::MAX as u64 {
        (n as u32, d as u32)
    } else {
        ratio_float(n as f64 / d as f64)
    }
}

/// Best small rational for a floating rate such as 23.976 -> 24000/1001.
fn ratio_float(x: f64) -> (u32, u32) {
    if !x.is_finite() || x <= 0. {
        return (0, 1);
    }
    const MAX_DEN: u64 = 1_000_000;
    let (mut h0, mut h1, mut k0, mut k1) = (0u64, 1u64, 1u64, 0u64);
    let mut v = x;
    for _ in 0..32 {
        let a = v.floor();
        if a > 1e9 {
            break;
        }
        let a = a as u64;
        let (h2, k2) = (
            a.saturating_mul(h1).saturating_add(h0),
            a.saturating_mul(k1).saturating_add(k0),
        );
        if k2 > MAX_DEN || h2 > u32::MAX as u64 {
            break;
        }
        h0 = h1;
        h1 = h2;
        k0 = k1;
        k1 = k2;
        let frac = v - a as f64;
        if frac < 1e-12 {
            break;
        }
        v = 1.0 / frac;
    }
    if h1 == 0 || k1 == 0 {
        return (0, 1);
    }
    let g = gcd(h1, k1);
    ((h1 / g) as u32, (k1 / g) as u32)
}

/// Snap measured frame rates to common video rates before using a rational.
fn rate_from_f64(x: f64) -> (u32, u32) {
    if !x.is_finite() || x <= 0. {
        return (0, 1);
    }
    const NICE: [(u32, u32); 16] = [
        (24000, 1001),
        (30000, 1001),
        (60000, 1001),
        (120000, 1001),
        (24, 1),
        (25, 1),
        (30, 1),
        (48, 1),
        (50, 1),
        (60, 1),
        (100, 1),
        (120, 1),
        (15, 1),
        (20, 1),
        (12, 1),
        (10, 1),
    ];
    for (n, d) in NICE {
        let c = n as f64 / d as f64;
        if (x - c).abs() / c < 2e-4 {
            return (n, d);
        }
    }
    ratio_float(x)
}

fn channel_layout(channels: u32) -> String {
    match channels {
        1 => "mono",
        2 => "stereo",
        3 => "2.1",
        4 => "4.0",
        5 => "5.0",
        6 => "5.1",
        7 => "6.1",
        8 => "7.1",
        _ => "",
    }
    .into()
}

fn color_primaries_name(v: u16) -> &'static str {
    match v {
        1 => "bt709",
        4 => "bt470m",
        5 => "bt470bg",
        6 => "smpte170m",
        7 => "smpte240m",
        8 => "film",
        9 => "bt2020",
        10 => "smpte428",
        11 => "smpte431",
        12 => "smpte432",
        22 => "jedec-p22",
        _ => "unknown",
    }
}

fn color_transfer_name(v: u16) -> &'static str {
    match v {
        1 => "bt709",
        4 => "gamma22",
        5 => "gamma28",
        6 => "smpte170m",
        7 => "smpte240m",
        8 => "linear",
        9 => "log",
        10 => "log-sqrt",
        11 => "iec61966-2-4",
        12 => "bt1361e",
        13 => "iec61966-2-1",
        14 => "bt2020-10",
        15 => "bt2020-12",
        16 => "smpte2084",
        17 => "smpte428",
        18 => "arib-std-b67",
        _ => "unknown",
    }
}

fn color_space_name(v: u16) -> &'static str {
    match v {
        0 => "gbr",
        1 => "bt709",
        4 => "fcc",
        5 => "bt470bg",
        6 => "smpte170m",
        7 => "smpte240m",
        8 => "ycgco",
        9 => "bt2020nc",
        10 => "bt2020c",
        14 => "ictcp",
        _ => "unknown",
    }
}

/// Read the first container signature and pick the right parser.
pub fn probe_path(path: &Path) -> Result<MediaInfo> {
    let mut r = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let len = r
        .get_ref()
        .metadata()
        .map_err(|e| e.to_string())?
        .len();
    let mut head = [0u8; 12];
    if len >= 12 {
        r.read_exact(&mut head).map_err(|e| e.to_string())?;
    }
    r.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    if head[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        parse_mkv(r)
    } else if &head[0..4] == b"RIFF" && &head[8..12] == b"AVI " {
        parse_avi(r, len)
    } else if len >= 12 {
        match &head[4..8] {
            b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide" | b"pnot" | b"styp" => {
                parse_mp4(r, len)
            }
            _ => Err("Unsupported file format.".into()),
        }
    } else {
        Err("Unsupported file format.".into())
    }
}

// ---------------------------------------------------------------------------
// Shared bit reader for codec headers (H.264 SPS, AAC AudioSpecificConfig)
// ---------------------------------------------------------------------------

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl<'a> Bits<'a> {
    fn new(d: &'a [u8]) -> Self {
        Self { d, pos: 0 }
    }
    fn bit(&mut self) -> Option<u32> {
        if self.pos >= self.d.len() * 8 {
            return None;
        }
        let b = (self.d[self.pos / 8] >> (7 - (self.pos % 8))) & 1;
        self.pos += 1;
        Some(b as u32)
    }
    fn bits(&mut self, n: u32) -> Option<u32> {
        if n > 32 {
            return None;
        }
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0u32;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        if zeros == 0 {
            return Some(0);
        }
        Some((((1u64 << zeros) - 1) + self.bits(zeros)? as u64) as u32)
    }
    fn se(&mut self) -> Option<i32> {
        let v = self.ue()? as i64;
        Some(if v % 2 == 1 {
            ((v + 1) / 2) as i32
        } else {
            -(v / 2) as i32
        })
    }
}

// ---------------------------------------------------------------------------
// Codec configuration records
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct ConfigInfo {
    profile: String,
    pix_fmt: String,
    /// Some(true) = interlaced fields, Some(false) = progressive, None = unknown.
    interlaced: Option<bool>,
}

impl Default for ConfigInfo {
    fn default() -> Self {
        Self {
            profile: String::new(),
            pix_fmt: "yuv420p".into(),
            interlaced: None,
        }
    }
}

fn parse_avcc(cfg: &[u8]) -> ConfigInfo {
    let mut out = ConfigInfo::default();
    if cfg.len() < 4 {
        return out;
    }
    let profile_idc = cfg[1];
    let compat = cfg[2];
    out.profile = match profile_idc {
        66 if compat & 0x40 != 0 => "Constrained Baseline".into(),
        66 => "Baseline".into(),
        77 => "Main".into(),
        88 => "Extended".into(),
        100 => "High".into(),
        110 => {
            out.pix_fmt = "yuv420p10le".into();
            "High 10".into()
        }
        122 => {
            out.pix_fmt = "yuv422p10le".into();
            "High 4:2:2".into()
        }
        244 => {
            out.pix_fmt = "yuv444p10le".into();
            "High 4:4:4 Predictive".into()
        }
        _ => String::new(),
    };
    if cfg.len() > 7 && (cfg[5] & 0x1f) > 0 {
        let n = u16::from_be_bytes([cfg[6], cfg[7]]) as usize;
        if n > 0 && 8 + n <= cfg.len() {
            if let Some(interlaced) = avc_sps_interlaced(&cfg[8..8 + n]) {
                out.interlaced = Some(interlaced);
            }
        }
    }
    out
}

/// Read frame_mbs_only_flag from an H.264 SPS NAL unit.
fn avc_sps_interlaced(nal: &[u8]) -> Option<bool> {
    if nal.len() < 4 {
        return None;
    }
    let mut rbsp = Vec::with_capacity(nal.len());
    let mut zeros = 0u8;
    for &b in &nal[1..] {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        if b == 0 {
            zeros += 1;
        } else {
            zeros = 0;
        }
        rbsp.push(b);
    }
    let mut r = Bits::new(&rbsp);
    let profile_idc = r.bits(8)?;
    r.bits(16)?;
    r.ue()?;
    if matches!(
        profile_idc,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
    ) {
        let chroma = r.ue()?;
        if chroma == 3 {
            r.bit()?;
        }
        r.ue()?;
        r.ue()?;
        r.bit()?;
        if r.bit()? == 1 {
            // Scaling matrices are rare; stop here and report "progressive".
            return Some(false);
        }
    }
    r.ue()?;
    match r.ue()? {
        0 => {
            r.ue()?;
        }
        1 => {
            r.bit()?;
            r.se()?;
            r.se()?;
            let n = r.ue()?;
            if n > 256 {
                return None;
            }
            for _ in 0..n {
                r.se()?;
            }
        }
        _ => {}
    }
    r.ue()?;
    r.bit()?;
    r.ue()?;
    r.ue()?;
    Some(r.bit()? == 0)
}

fn parse_hvcc(cfg: &[u8]) -> ConfigInfo {
    let mut out = ConfigInfo::default();
    if cfg.len() < 23 {
        return out;
    }
    out.profile = match cfg[1] & 0x1f {
        1 => "Main".into(),
        2 => "Main 10".into(),
        3 => "Main Still Picture".into(),
        4 => "Rext".into(),
        _ => String::new(),
    };
    let chroma = cfg[16] & 3;
    let depth = 8 + (cfg[17] & 7);
    out.pix_fmt = match (chroma, depth) {
        (0, 8) => "gray".into(),
        (0, _) => format!("gray{depth}le"),
        (1, 8) => "yuv420p".into(),
        (1, _) => format!("yuv420p{depth}le"),
        (2, 8) => "yuv422p".into(),
        (2, _) => format!("yuv422p{depth}le"),
        (_, 8) => "yuv444p".into(),
        (_, _) => format!("yuv444p{depth}le"),
    };
    let progressive = cfg[6] & 0x80 != 0;
    let interlaced_source = cfg[6] & 0x40 != 0;
    let frame_only = cfg[6] & 0x10 != 0;
    if interlaced_source && !frame_only {
        out.interlaced = Some(true);
    } else if progressive || frame_only {
        out.interlaced = Some(false);
    }
    out
}

fn parse_av1c(cfg: &[u8]) -> ConfigInfo {
    let mut out = ConfigInfo::default();
    if cfg.len() < 4 {
        return out;
    }
    out.profile = match cfg[1] >> 5 {
        0 => "Main".into(),
        1 => "High".into(),
        2 => "Professional".into(),
        _ => String::new(),
    };
    let high = cfg[2] & 0x40 != 0;
    let twelve = cfg[2] & 0x20 != 0;
    let mono = cfg[2] & 0x10 != 0;
    let sub_x = cfg[2] & 0x08 != 0;
    let sub_y = cfg[2] & 0x04 != 0;
    let depth = if twelve {
        12
    } else if high {
        10
    } else {
        8
    };
    out.pix_fmt = if mono {
        if depth == 8 {
            "gray".into()
        } else {
            format!("gray{depth}le")
        }
    } else if sub_x && sub_y {
        if depth == 8 {
            "yuv420p".into()
        } else {
            format!("yuv420p{depth}le")
        }
    } else if sub_x {
        if depth == 8 {
            "yuv422p".into()
        } else {
            format!("yuv422p{depth}le")
        }
    } else if depth == 8 {
        "yuv444p".into()
    } else {
        format!("yuv444p{depth}le")
    };
    out
}

fn parse_vpcc(cfg: &[u8]) -> ConfigInfo {
    let mut out = ConfigInfo::default();
    // In MP4 the box payload starts with version/flags; in Matroska it can be raw.
    let body = if cfg.len() >= 12 && cfg[0] == 1 && cfg[1] == 0 && cfg[2] == 0 && cfg[3] == 0 {
        &cfg[4..]
    } else {
        cfg
    };
    if body.len() < 3 {
        return out;
    }
    out.profile = match body[0] {
        0 => "Profile 0".into(),
        1 => "Profile 1".into(),
        2 => "Profile 2".into(),
        3 => "Profile 3".into(),
        _ => String::new(),
    };
    let depth = body[2] >> 4;
    let subsampling = (body[2] >> 1) & 7;
    let depth = if depth == 0 { 8 } else { depth };
    let name = match subsampling {
        0 | 1 => "yuv420",
        2 => "yuv422",
        _ => "yuv444",
    };
    out.pix_fmt = if depth == 8 {
        format!("{name}p")
    } else {
        format!("{name}p{depth}le")
    };
    out
}

const AAC_RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];

/// Returns (profile, sample_rate, channels). Zero means "not present".
fn aac_asc_fields(asc: &[u8]) -> (String, u32, u32) {
    let mut r = Bits::new(asc);
    let aot = match r.bits(5) {
        Some(31) => match r.bits(6) {
            Some(v) => v + 32,
            None => return (String::new(), 0, 0),
        },
        Some(v) => v,
        None => return (String::new(), 0, 0),
    };
    let idx = r.bits(4).unwrap_or(15);
    let rate = match idx {
        0..=12 => AAC_RATES[idx as usize],
        15 => r.bits(24).unwrap_or(0),
        _ => 0,
    };
    let channels = match r.bits(4).unwrap_or(0) {
        1 => 1,
        2 => 2,
        3 => 3,
        4 => 4,
        5 => 5,
        6 => 6,
        7 => 8,
        _ => 0,
    };
    let profile = match aot {
        1 => "Main",
        2 => "LC",
        3 => "SSR",
        4 => "LTP",
        5 => "HE-AAC",
        17 => "ER LC",
        23 => "LD",
        29 => "HE-AACv2",
        39 => "ELD",
        _ => "",
    };
    (profile.into(), rate, channels)
}

#[derive(Default)]
struct EsdsState {
    oti: u8,
    asc: Vec<u8>,
}

fn desc_len(d: &[u8]) -> Option<(usize, usize)> {
    let mut size = 0usize;
    for (i, &b) in d.iter().take(4).enumerate() {
        size = (size << 7) | (b & 0x7f) as usize;
        if b & 0x80 == 0 {
            return Some((size, i + 1));
        }
    }
    None
}

fn walk_descriptors(mut d: &[u8], state: &mut EsdsState) {
    while d.len() >= 2 {
        let tag = d[0];
        let Some((size, used)) = desc_len(&d[1..]) else {
            return;
        };
        if 1 + used + size > d.len() {
            return;
        }
        let body = &d[1 + used..1 + used + size];
        match tag {
            0x03 => {
                if body.len() < 3 {
                    return;
                }
                let flags = body[2];
                let mut skip = 3usize;
                if flags & 0x80 != 0 {
                    skip += 2;
                }
                if flags & 0x40 != 0 && body.len() > skip {
                    skip += 1 + body[skip] as usize;
                }
                if flags & 0x20 != 0 {
                    skip += 2;
                }
                if skip <= body.len() {
                    walk_descriptors(&body[skip..], state);
                }
            }
            0x04 => {
                if body.is_empty() {
                    return;
                }
                state.oti = body[0];
                if body.len() > 13 {
                    walk_descriptors(&body[13..], state);
                }
            }
            0x05 => state.asc = body.to_vec(),
            _ => {}
        }
        d = &d[1 + used + size..];
    }
}

/// Fill profile, codec and track fields from an esds box payload (after version/flags).
fn apply_esds(esds: &[u8], audio: &mut AudioInfo, rate: &mut u32, channels: &mut u32) {
    let mut state = EsdsState::default();
    walk_descriptors(esds, &mut state);
    match state.oti {
        0x69 | 0x6b => audio.codec = "mp3".into(),
        0xa5 => audio.codec = "ac3".into(),
        0xa6 => audio.codec = "eac3".into(),
        0x40 => audio.codec = "aac".into(),
        _ => {}
    }
    if !state.asc.is_empty() {
        if audio.codec == "aac" {
            let (profile, sr, ch) = aac_asc_fields(&state.asc);
            audio.profile = profile;
            if sr > 0 {
                *rate = sr;
            }
            if ch > 0 {
                *channels = ch;
            }
        }
        audio.extradata_hash = hash(&state.asc);
    }
}

// ---------------------------------------------------------------------------
// MP4 / MOV (ISO BMFF)
// ---------------------------------------------------------------------------

fn be16(d: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([d[o], d[o + 1]])
}

fn be32(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn be64(d: &[u8], o: usize) -> u64 {
    u64::from_be_bytes([
        d[o],
        d[o + 1],
        d[o + 2],
        d[o + 3],
        d[o + 4],
        d[o + 5],
        d[o + 6],
        d[o + 7],
    ])
}

fn sub_boxes(mut d: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    while d.len() >= 8 {
        let mut size = be32(d, 0) as u64;
        let typ = [d[4], d[5], d[6], d[7]];
        let mut header = 8u64;
        if size == 1 {
            if d.len() < 16 {
                break;
            }
            size = be64(d, 8);
            header = 16;
        } else if size == 0 {
            size = d.len() as u64;
        }
        if size < header || size > d.len() as u64 {
            break;
        }
        out.push((typ, &d[header as usize..size as usize]));
        d = &d[size as usize..];
    }
    out
}

fn child<'a>(boxes: &[([u8; 4], &'a [u8])], typ: &[u8; 4]) -> Option<&'a [u8]> {
    boxes
        .iter()
        .find(|(t, _)| t == typ)
        .map(|(_, payload)| *payload)
}

fn parse_mp4(mut r: BufReader<File>, len: u64) -> Result<MediaInfo> {
    let mut pos = 0u64;
    while pos + 8 <= len {
        r.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 16];
        r.read_exact(&mut h[..8]).map_err(|e| e.to_string())?;
        let mut size = be32(&h, 0) as u64;
        let typ = [h[4], h[5], h[6], h[7]];
        let mut header = 8u64;
        if size == 1 {
            r.read_exact(&mut h[8..16]).map_err(|e| e.to_string())?;
            size = be64(&h, 8);
            header = 16;
        } else if size == 0 {
            size = len.saturating_sub(pos);
        }
        if size < header {
            return Err("Invalid MP4 box.".into());
        }
        if &typ == b"moov" {
            let payload_len = size - header;
            if payload_len > 512 * 1024 * 1024 {
                return Err("MP4 header is too large.".into());
            }
            let mut buf = vec![0u8; payload_len as usize];
            r.read_exact(&mut buf).map_err(|e| e.to_string())?;
            return parse_moov(&buf);
        }
        pos = pos.saturating_add(size);
    }
    Err("Missing MP4 movie header.".into())
}

fn parse_moov(moov: &[u8]) -> Result<MediaInfo> {
    let boxes = sub_boxes(moov);
    let mut info = MediaInfo::default();
    let mut movie_duration = 0f64;
    if let Some(p) = child(&boxes, b"mvhd") {
        if p.len() >= 20 {
            if p[0] == 1 && p.len() >= 32 {
                let ts = be32(p, 20) as f64;
                if ts > 0. {
                    movie_duration = be64(p, 24) as f64 / ts;
                }
            } else {
                let ts = be32(p, 12) as f64;
                if ts > 0. {
                    movie_duration = be32(p, 16) as f64 / ts;
                }
            }
        }
    }
    let mut track_duration = 0f64;
    for (typ, payload) in &boxes {
        if typ == b"trak" {
            if let Some((dur, stream)) = parse_trak(payload) {
                track_duration = track_duration.max(dur);
                match stream {
                    Mp4Stream::Video(v) => info.video = Some(v),
                    Mp4Stream::Audio(a) => info.audio.push(a),
                }
            }
        }
    }
    if info.video.is_none() {
        return Err("No video stream.".into());
    }
    info.duration = if movie_duration > 0. {
        movie_duration
    } else {
        track_duration
    };
    Ok(info)
}

enum Mp4Stream {
    Video(VideoInfo),
    Audio(AudioInfo),
}

struct StblData<'a> {
    stsd: &'a [u8],
    samples: u64,
    media_duration: u64,
    bytes: u64,
    sample_count: u64,
}

fn parse_stbl(stbl: &[u8]) -> Option<StblData<'_>> {
    let boxes = sub_boxes(stbl);
    let stsd = child(&boxes, b"stsd")?;
    let mut samples = 0u64;
    let mut media_duration = 0u64;
    if let Some(p) = child(&boxes, b"stts") {
        if p.len() >= 8 {
            let n = be32(p, 4) as usize;
            for i in 0..n.min(1_000_000) {
                let o = 8 + i * 8;
                if o + 8 > p.len() {
                    break;
                }
                let count = be32(p, o) as u64;
                let delta = be32(p, o + 4) as u64;
                samples += count;
                media_duration += count * delta;
            }
        }
    }
    let mut bytes = 0u64;
    let mut sample_count = 0u64;
    if let Some(p) = child(&boxes, b"stsz") {
        if p.len() >= 12 {
            let sz = be32(p, 4) as u64;
            let count = be32(p, 8) as u64;
            sample_count = count;
            if sz > 0 {
                bytes = sz * count;
            } else {
                for i in 0..count {
                    let o = 12 + i as usize * 4;
                    if o + 4 > p.len() {
                        break;
                    }
                    bytes += be32(p, o) as u64;
                }
            }
        }
    }
    Some(StblData {
        stsd,
        samples,
        media_duration,
        bytes,
        sample_count,
    })
}

fn parse_trak(trak: &[u8]) -> Option<(f64, Mp4Stream)> {
    let trak_boxes = sub_boxes(trak);
    let mdia = child(&trak_boxes, b"mdia")?;
    let mboxes = sub_boxes(mdia);
    let mut handler = [0u8; 4];
    if let Some(p) = child(&mboxes, b"hdlr") {
        if p.len() >= 12 {
            handler.copy_from_slice(&p[8..12]);
        }
    }
    if &handler != b"vide" && &handler != b"soun" {
        return None;
    }
    let mut timescale = 0u32;
    let mut mdhd_duration = 0u64;
    if let Some(p) = child(&mboxes, b"mdhd") {
        if p.len() >= 20 {
            if p[0] == 1 {
                if p.len() >= 32 {
                    timescale = be32(p, 20);
                    mdhd_duration = be64(p, 24);
                }
            } else {
                timescale = be32(p, 12);
                mdhd_duration = be32(p, 16) as u64;
            }
        }
    }
    let minf = child(&mboxes, b"minf")?;
    let stbl = child(&sub_boxes(minf), b"stbl")?;
    let data = parse_stbl(stbl)?;
    let (fourcc, entry) = parse_stsd(data.stsd)?;
    let media_dur = if timescale > 0 {
        data.media_duration as f64 / timescale as f64
    } else {
        0.
    };
    let track_dur = if mdhd_duration > 0 && timescale > 0 {
        mdhd_duration as f64 / timescale as f64
    } else {
        media_dur
    };
    if &handler == b"vide" {
        let v = parse_mp4_video(
            entry,
            fourcc,
            timescale,
            data.samples.max(data.sample_count),
            data.media_duration,
            data.bytes,
            track_dur,
        )?;
        Some((track_dur, Mp4Stream::Video(v)))
    } else {
        let a = parse_mp4_audio(entry, fourcc);
        Some((track_dur, Mp4Stream::Audio(a)))
    }
}

fn parse_stsd(p: &[u8]) -> Option<([u8; 4], &[u8])> {
    if p.len() < 16 || be32(p, 4) == 0 {
        return None;
    }
    let size = be32(p, 8) as usize;
    if size < 16 || 8 + size > p.len() {
        return None;
    }
    Some(([p[12], p[13], p[14], p[15]], &p[16..8 + size]))
}

fn video_codec(fourcc: &[u8; 4]) -> &'static str {
    match fourcc {
        b"avc1" | b"avc3" | b"AVC1" | b"H264" | b"h264" | b"X264" | b"x264" | b"VSSH" => "h264",
        b"hvc1" | b"hev1" | b"hvc2" | b"HEVC" | b"hevc" | b"H265" | b"h265" | b"dvh1" | b"dvhe" => {
            "hevc"
        }
        b"av01" | b"AV01" => "av1",
        b"vp09" | b"VP09" | b"VP90" => "vp9",
        b"vp08" | b"VP80" => "vp8",
        b"mp4v" | b"MP4V" | b"XVID" | b"xvid" | b"DIVX" | b"divx" | b"DX50" | b"FMP4" => "mpeg4",
        b"m2v1" | b"mpg2" | b"MPG2" => "mpeg2video",
        b"mjpa" | b"mjpb" | b"MJPG" | b"mjpg" | b"jpeg" => "mjpeg",
        b"apch" | b"apcn" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => "prores",
        _ => "unknown",
    }
}

fn audio_codec(fourcc: &[u8; 4]) -> &'static str {
    match fourcc {
        b"mp4a" | b"MP4A" => "aac",
        b"alac" | b"ALAC" => "alac",
        b"Opus" | b"opus" | b"OPUS" => "opus",
        b"fLaC" | b"FLAC" | b"flac" => "flac",
        b"ac-3" | b"AC-3" | b"ac3 " => "ac3",
        b"ec-3" | b"EC-3" | b"eac3" => "eac3",
        b".mp3" | b"mp3 " | b"MP3 " => "mp3",
        b"dtsc" | b"dtsh" | b"dtsl" | b"dtse" => "dts",
        b"samr" => "amr_nb",
        b"sawb" => "amr_wb",
        b"twos" | b"sowt" | b"lpcm" | b"in24" | b"in32" | b"fl32" | b"fl64" | b"raw " => "pcm",
        b"ulaw" => "pcm_mulaw",
        b"alaw" => "pcm_alaw",
        _ => "unknown",
    }
}

fn codec_config(codec: &str, kids: &[([u8; 4], &[u8])]) -> (ConfigInfo, String) {
    let mut cfg = ConfigInfo::default();
    let mut hash_value = String::new();
    let tag: &[u8; 4] = match codec {
        "h264" => b"avcC",
        "hevc" => b"hvcC",
        "av1" => b"av1C",
        "vp9" => b"vpcC",
        _ => b"    ",
    };
    if let Some(raw) = child(kids, tag) {
        hash_value = hash(raw);
        cfg = match codec {
            "h264" => parse_avcc(raw),
            "hevc" => parse_hvcc(raw),
            "av1" => parse_av1c(raw),
            "vp9" => parse_vpcc(raw),
            _ => cfg,
        };
    }
    (cfg, hash_value)
}

fn parse_mp4_video(
    entry: &[u8],
    fourcc: [u8; 4],
    timescale: u32,
    samples: u64,
    media_duration: u64,
    bytes: u64,
    track_dur: f64,
) -> Option<VideoInfo> {
    if entry.len() < 78 {
        return None;
    }
    let width = be16(entry, 24) as u32;
    let height = be16(entry, 26) as u32;
    let kids = sub_boxes(&entry[78..]);
    let codec = video_codec(&fourcc);
    let (cfg, extradata_hash) = codec_config(codec, &kids);
    let mut pix_fmt = cfg.pix_fmt.clone();
    let mut profile = cfg.profile.clone();
    match codec {
        "mjpeg" => pix_fmt = "yuvj420p".into(),
        "prores" => {
            pix_fmt = "yuv422p10le".into();
            profile = match &fourcc {
                b"apch" => "HQ",
                b"apcn" => "Standard",
                b"apcs" => "LT",
                b"apco" => "Proxy",
                b"ap4h" => "4444",
                b"ap4x" => "4444 XQ",
                _ => "",
            }
            .into();
        }
        _ => {}
    }
    let mut sar = (1u32, 1u32);
    if let Some(p) = child(&kids, b"pasp") {
        if p.len() >= 8 {
            let h = be32(p, 0);
            let v = be32(p, 4);
            if h > 0 && v > 0 {
                sar = ratio(h as u64, v as u64);
            }
        }
    }
    let mut range = "unknown";
    let mut color = ("unknown", "unknown", "unknown");
    if let Some(p) = child(&kids, b"colr") {
        if p.len() >= 10 && (&p[0..4] == b"nclx" || &p[0..4] == b"nclc") {
            color = (
                color_primaries_name(be16(p, 4)),
                color_transfer_name(be16(p, 6)),
                color_space_name(be16(p, 8)),
            );
            if &p[0..4] == b"nclx" && p.len() >= 11 {
                range = if p[10] & 0x80 != 0 { "pc" } else { "tv" };
            }
        }
    }
    let mut field_order = "progressive".to_string();
    if let Some(p) = child(&kids, b"fiel") {
        if !p.is_empty() && p[0] == 2 {
            field_order = "tt".into();
        }
    } else if cfg.interlaced == Some(true) {
        field_order = "tt".into();
    }
    let rate = if timescale > 0 && samples > 0 && media_duration > 0 {
        ratio(samples * timescale as u64, media_duration)
    } else {
        (0, 1)
    };
    let fps = if rate.0 > 0 && rate.1 > 0 {
        rate.0 as f64 / rate.1 as f64
    } else {
        0.
    };
    let bitrate = if track_dur > 0. {
        (bytes as f64 * 8. / track_dur).round() as u64
    } else {
        0
    };
    Some(VideoInfo {
        codec: codec.into(),
        profile,
        pix_fmt,
        width,
        height,
        sar,
        fps,
        rate,
        frames: samples,
        bitrate,
        field_order,
        color_primaries: color.0.into(),
        color_transfer: color.1.into(),
        color_space: color.2.into(),
        color_range: range.into(),
        extradata_hash,
    })
}

fn parse_mp4_audio(entry: &[u8], fourcc: [u8; 4]) -> AudioInfo {
    let mut rate = if entry.len() >= 28 {
        be32(entry, 24) >> 16
    } else {
        0
    };
    let mut channels = if entry.len() >= 18 {
        be16(entry, 16) as u32
    } else {
        0
    };
    let codec = audio_codec(&fourcc).to_string();
    let kids: Vec<([u8; 4], &[u8])> = if entry.len() > 28 {
        sub_boxes(&entry[28..])
    } else {
        Vec::new()
    };
    let mut audio = AudioInfo {
        codec,
        profile: String::new(),
        sample_rate: 0,
        channels: 0,
        channel_layout: String::new(),
        extradata_hash: String::new(),
    };
    let mut esds = child(&kids, b"esds");
    if esds.is_none() {
        if let Some(wave) = child(&kids, b"wave") {
            let inner = sub_boxes(wave);
            esds = child(&inner, b"esds");
        }
    }
    if let Some(p) = esds {
        if p.len() > 4 {
            apply_esds(&p[4..], &mut audio, &mut rate, &mut channels);
        }
    }
    if audio.extradata_hash.is_empty() {
        for (t, p) in &kids {
            if matches!(t, b"esds" | b"wave" | b"btrt" | b"chnl") {
                continue;
            }
            audio.extradata_hash = hash(p);
            break;
        }
    }
    if audio.codec == "alac" {
        if let Some(p) = child(&kids, b"alac") {
            if p.len() >= 28 {
                rate = be32(p, 20);
                channels = be32(p, 24);
            }
        }
    }
    if audio.codec == "opus" {
        rate = 48000;
        if let Some(p) = child(&kids, b"dOps") {
            if p.len() >= 2 {
                channels = p[1] as u32;
            }
        }
    }
    audio.sample_rate = rate;
    audio.channels = channels;
    audio.channel_layout = channel_layout(channels);
    audio
}

// ---------------------------------------------------------------------------
// Matroska / WebM (EBML)
// ---------------------------------------------------------------------------

fn read_vint_id<R: Read>(r: &mut R) -> std::io::Result<Option<u64>> {
    let mut first = [0u8; 1];
    if r.read(&mut first)? == 0 {
        return Ok(None);
    }
    let b = first[0];
    let lz = b.leading_zeros() as usize;
    if lz >= 4 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "bad EBML id",
        ));
    }
    let len = lz + 1;
    let mut v = b as u64;
    for _ in 1..len {
        let mut x = [0u8; 1];
        r.read_exact(&mut x)?;
        v = (v << 8) | x[0] as u64;
    }
    Ok(Some(v))
}

fn read_vint_size<R: Read>(r: &mut R) -> std::io::Result<(u64, bool)> {
    let mut x = [0u8; 1];
    r.read_exact(&mut x)?;
    let b = x[0];
    let lz = b.leading_zeros() as usize;
    if lz >= 8 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "bad EBML size",
        ));
    }
    let len = lz + 1;
    let mut v = (b as u64) & ((1u64 << (8 - len)) - 1);
    for _ in 1..len {
        let mut y = [0u8; 1];
        r.read_exact(&mut y)?;
        v = (v << 8) | y[0] as u64;
    }
    let unknown = v == (1u64 << (7 * len)) - 1;
    Ok((v, unknown))
}

fn read_header<R: Read>(r: &mut R) -> std::io::Result<Option<(u64, u64, bool)>> {
    let Some(id) = read_vint_id(r)? else {
        return Ok(None);
    };
    let (size, unknown) = read_vint_size(r)?;
    Ok(Some((id, size, unknown)))
}

fn skip_bytes<R: Read + Seek>(r: &mut R, size: u64) -> std::io::Result<()> {
    let target = r.stream_position()?.saturating_add(size);
    r.seek(SeekFrom::Start(target))?;
    Ok(())
}

fn read_payload<R: Read>(r: &mut R, size: u64, cap: u64) -> std::io::Result<Vec<u8>> {
    if size > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Matroska element is too large",
        ));
    }
    let mut buf = vec![0u8; size as usize];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

/// Split an in-memory EBML buffer into (id, payload) pairs.
fn elements(mut d: &[u8]) -> Vec<(u64, &[u8])> {
    let mut out = Vec::new();
    while d.len() >= 2 {
        let b = d[0];
        let lz = b.leading_zeros() as usize;
        if lz >= 4 || d.len() < lz + 1 + 1 {
            break;
        }
        let ilen = lz + 1;
        let mut id = 0u64;
        for &x in &d[..ilen] {
            id = (id << 8) | x as u64;
        }
        let rest = &d[ilen..];
        let sb = rest[0];
        let slz = sb.leading_zeros() as usize;
        if slz >= 8 || rest.len() < slz + 1 {
            break;
        }
        let slen = slz + 1;
        let mut size = (sb as u64) & ((1u64 << (8 - slen)) - 1);
        for &x in &rest[1..slen] {
            size = (size << 8) | x as u64;
        }
        let unknown = size == (1u64 << (7 * slen)) - 1;
        let body = &rest[slen..];
        if unknown || size > body.len() as u64 {
            break;
        }
        out.push((id, &body[..size as usize]));
        d = &body[size as usize..];
    }
    out
}

fn uint(d: &[u8]) -> u64 {
    d.iter()
        .take(8)
        .fold(0u64, |a, &b| (a << 8) | b as u64)
}

fn float(d: &[u8]) -> f64 {
    match d.len() {
        4 => f32::from_be_bytes([d[0], d[1], d[2], d[3]]) as f64,
        8 => f64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]),
        _ => 0.,
    }
}

fn text(d: &[u8]) -> String {
    String::from_utf8_lossy(d)
        .trim_matches('\0')
        .trim()
        .to_string()
}

#[derive(Default)]
struct MkvTrack {
    uid: u64,
    kind: u64,
    codec_id: String,
    private: Vec<u8>,
    default_duration: u64,
    width: u32,
    height: u32,
    display_width: u32,
    display_height: u32,
    interlaced: u8,
    field_order: u8,
    matrix: u16,
    range: u8,
    transfer: u16,
    primaries: u16,
    sample_rate: f64,
    channels: u64,
}

fn parse_track(body: &[u8]) -> MkvTrack {
    let mut t = MkvTrack::default();
    for (id, b) in elements(body) {
        match id {
            0x73C5 => t.uid = uint(b),
            0x83 => t.kind = uint(b),
            0x86 => t.codec_id = text(b),
            0x63A2 => t.private = b.to_vec(),
            0x23E383 => t.default_duration = uint(b),
            0xE0 => {
                for (vid, vb) in elements(b) {
                    match vid {
                        0xB0 => t.width = uint(vb) as u32,
                        0xBA => t.height = uint(vb) as u32,
                        0x54B0 => t.display_width = uint(vb) as u32,
                        0x54BA => t.display_height = uint(vb) as u32,
                        0x9A => t.interlaced = uint(vb) as u8,
                        0x9D => t.field_order = uint(vb) as u8,
                        0x55B0 => {
                            for (cid, cb) in elements(vb) {
                                match cid {
                                    0x55B1 => t.matrix = uint(cb) as u16,
                                    0x55B9 => t.range = uint(cb) as u8,
                                    0x55BA => t.transfer = uint(cb) as u16,
                                    0x55BB => t.primaries = uint(cb) as u16,
                                    _ => {}
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            0xE1 => {
                for (aid, ab) in elements(b) {
                    match aid {
                        0xB5 => t.sample_rate = float(ab),
                        0x9F => t.channels = uint(ab),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    t
}

/// Collect (track_uid, tag_name, tag_value) from a Matroska Tags element.
fn collect_tags(tags: &[u8], out: &mut Vec<(u64, String, String)>) {
    for (id, tag) in elements(tags) {
        if id != 0x7373 {
            continue;
        }
        let mut uid = 0u64;
        let mut simple: Vec<(String, String)> = Vec::new();
        for (cid, cb) in elements(tag) {
            match cid {
                0x63C0 => {
                    for (tid, tb) in elements(cb) {
                        if tid == 0x63C5 {
                            uid = uint(tb);
                        }
                    }
                }
                0x67C8 => {
                    let mut name = String::new();
                    let mut value = String::new();
                    for (sid, sb) in elements(cb) {
                        match sid {
                            0x45A3 => name = text(sb),
                            0x4487 => value = text(sb),
                            _ => {}
                        }
                    }
                    if !name.is_empty() {
                        simple.push((name, value));
                    }
                }
                _ => {}
            }
        }
        for (name, value) in simple {
            out.push((uid, name, value));
        }
    }
}

fn parse_mkv_duration(s: &str) -> Option<f64> {
    let mut parts = s.split(':');
    let h: f64 = parts.next()?.trim().parse().ok()?;
    let m: f64 = parts.next()?.trim().parse().ok()?;
    let sec: f64 = parts.next()?.trim().parse().ok()?;
    let v = h * 3600. + m * 60. + sec;
    (v.is_finite() && v > 0.).then_some(v)
}

fn mkv_audio_codec(id: &str) -> &'static str {
    match id {
        "A_AAC" | "A_AAC/MPEG4/LC" | "A_AAC/MPEG4/LC/SBR" | "A_AAC/MPEG4/MAIN"
        | "A_AAC/MPEG4/SSR" | "A_AAC/MPEG4/LTP" | "A_AAC/MPEG2/LC" | "A_AAC/MPEG2/LC/SBR" => "aac",
        "A_OPUS" => "opus",
        "A_VORBIS" => "vorbis",
        "A_FLAC" => "flac",
        "A_AC3" | "A_AC3/BSID9" | "A_AC3/BSID10" => "ac3",
        "A_EAC3" => "eac3",
        "A_DTS" | "A_DTS/EXPRESS" | "A_DTS/LOSSLESS" => "dts",
        "A_TRUEHD" => "truehd",
        "A_MPEG/L3" => "mp3",
        "A_MPEG/L2" => "mp2",
        "A_MPEG/L1" => "mp1",
        "A_PCM/INT/LIT" => "pcm_s16le",
        "A_PCM/INT/BIG" => "pcm_s16be",
        "A_PCM/FLOAT/IEEE" => "pcm_f32le",
        "A_ALAC" => "alac",
        "A_WAVPACK4" => "wavpack",
        _ => "unknown",
    }
}

fn mkv_video_codec(codec_id: &str, private: &[u8]) -> &'static str {
    match codec_id {
        "V_MPEG4/ISO/AVC" => "h264",
        "V_MPEGH/ISO/HEVC" => "hevc",
        "V_AV1" => "av1",
        "V_VP9" => "vp9",
        "V_VP8" => "vp8",
        "V_MPEG4/ISO/ASP" | "V_MPEG4/ISO/SP" | "V_MPEG4/ISO/AP" => "mpeg4",
        "V_MPEG2" => "mpeg2video",
        "V_MPEG1" => "mpeg1video",
        "V_MJPEG" => "mjpeg",
        "V_PRORES" => "prores",
        "V_MS/VFW/FOURCC" if private.len() >= 20 => {
            let fourcc = [private[16], private[17], private[18], private[19]];
            video_codec(&fourcc)
        }
        _ => "unknown",
    }
}

fn parse_mkv(mut r: BufReader<File>) -> Result<MediaInfo> {
    let Some((id, size, unknown)) = read_header(&mut r).map_err(|e| e.to_string())? else {
        return Err("Empty file.".into());
    };
    if id != 0x1A45DFA3 || unknown {
        return Err("Invalid Matroska file.".into());
    }
    skip_bytes(&mut r, size).map_err(|e| e.to_string())?;
    let mut scale = 1_000_000u64;
    let mut info_dur = 0f64;
    let mut tracks_buf: Option<Vec<u8>> = None;
    let mut tags_buf: Option<Vec<u8>> = None;
    loop {
        let Some((id, size, unknown)) = read_header(&mut r).map_err(|e| e.to_string())? else {
            break;
        };
        match id {
            0x18538067 => {
                // Segment: children follow directly.
            }
            0x1549A966 => {
                let buf = read_payload(&mut r, size, 1 << 20).map_err(|e| e.to_string())?;
                for (id, body) in elements(&buf) {
                    match id {
                        0x2AD7B1 => scale = uint(body).max(1),
                        0x4489 => info_dur = float(body),
                        _ => {}
                    }
                }
            }
            0x1654AE6B => {
                if tracks_buf.is_none() {
                    tracks_buf =
                        Some(read_payload(&mut r, size, 16 << 20).map_err(|e| e.to_string())?);
                } else {
                    skip_bytes(&mut r, size).map_err(|e| e.to_string())?;
                }
            }
            0x1254C367 => {
                tags_buf = Some(read_payload(&mut r, size, 16 << 20).map_err(|e| e.to_string())?);
                if tracks_buf.is_some() {
                    break;
                }
            }
            _ => {
                if unknown {
                    break;
                }
                skip_bytes(&mut r, size).map_err(|e| e.to_string())?;
            }
        }
    }
    let tracks_buf = tracks_buf.ok_or("Missing Matroska tracks.")?;
    let mut tracks = Vec::new();
    for (id, body) in elements(&tracks_buf) {
        if id == 0xAE {
            tracks.push(parse_track(body));
        }
    }
    let mut tags: Vec<(u64, String, String)> = Vec::new();
    if let Some(t) = &tags_buf {
        collect_tags(t, &mut tags);
    }
    let mut info = MediaInfo {
        duration: (info_dur * scale as f64 / 1e9).max(0.),
        ..Default::default()
    };
    let tag = |uid: u64, name: &str| -> Option<String> {
        tags.iter()
            .find(|(u, n, _)| *u == uid && n.eq_ignore_ascii_case(name))
            .map(|(_, _, v)| v.clone())
    };
    let mut track_dur = 0f64;
    for t in &tracks {
        let stats_dur = tag(t.uid, "DURATION").and_then(|s| parse_mkv_duration(&s));
        match t.kind {
            1 if info.video.is_none() && t.width > 0 && t.height > 0 => {
                let dur = stats_dur.unwrap_or(info.duration);
                track_dur = track_dur.max(dur);
                let codec = mkv_video_codec(&t.codec_id, &t.private);
                let cfg = match codec {
                    "h264" => parse_avcc(&t.private),
                    "hevc" => parse_hvcc(&t.private),
                    "av1" => parse_av1c(&t.private),
                    "vp9" => parse_vpcc(&t.private),
                    "mjpeg" => ConfigInfo {
                        pix_fmt: "yuvj420p".into(),
                        ..Default::default()
                    },
                    "prores" => ConfigInfo {
                        pix_fmt: "yuv422p10le".into(),
                        ..Default::default()
                    },
                    _ => ConfigInfo::default(),
                };
                let mut sar = (1u32, 1u32);
                if t.display_width > 0
                    && t.display_height > 0
                    && (t.display_width != t.width || t.display_height != t.height)
                {
                    let r = ratio(
                        t.display_width as u64 * t.height as u64,
                        t.display_height as u64 * t.width as u64,
                    );
                    if r.0 > 0 && r.1 > 0 {
                        sar = r;
                    }
                }
                let frames = tag(t.uid, "NUMBER_OF_FRAMES")
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                let (rate, fps) = if t.default_duration > 0 {
                    let r = rate_from_f64(1e9 / t.default_duration as f64);
                    let f = r.0 as f64 / r.1.max(1) as f64;
                    (r, f)
                } else if frames > 0 && dur > 0. {
                    let r = rate_from_f64(frames as f64 / dur);
                    (r, frames as f64 / dur)
                } else {
                    ((0, 1), 0.)
                };
                let bitrate = tag(t.uid, "NUMBER_OF_BYTES")
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .filter(|_| dur > 0.)
                    .map(|b| (b as f64 * 8. / dur).round() as u64)
                    .unwrap_or(0);
                let field_order = if t.interlaced == 1 || matches!(t.field_order, 1 | 9) {
                    if t.field_order == 9 { "bb" } else { "tt" }
                } else {
                    "progressive"
                };
                info.video = Some(VideoInfo {
                    codec: codec.into(),
                    profile: cfg.profile,
                    pix_fmt: cfg.pix_fmt,
                    width: t.width,
                    height: t.height,
                    sar,
                    fps,
                    rate,
                    frames,
                    bitrate,
                    field_order: field_order.into(),
                    color_primaries: color_primaries_name(t.primaries).into(),
                    color_transfer: color_transfer_name(t.transfer).into(),
                    color_space: if t.matrix == 0 {
                        "unknown"
                    } else {
                        color_space_name(t.matrix)
                    }
                    .into(),
                    color_range: match t.range {
                        1 => "tv",
                        2 => "pc",
                        _ => "unknown",
                    }
                    .into(),
                    extradata_hash: if t.private.is_empty() {
                        String::new()
                    } else {
                        hash(&t.private)
                    },
                });
            }
            2 => {
                let codec = mkv_audio_codec(&t.codec_id);
                let mut rate = t.sample_rate;
                let mut channels = t.channels.max(1) as u32;
                let mut profile = String::new();
                match codec {
                    "aac" => {
                        let (p, sr, ch) = aac_asc_fields(&t.private);
                        profile = p;
                        if sr > 0 {
                            rate = sr as f64;
                        }
                        if ch > 0 {
                            channels = ch;
                        }
                    }
                    "opus" => {
                        if t.private.len() >= 10 {
                            channels = t.private[9] as u32;
                        }
                        if rate <= 0. {
                            rate = 48000.;
                        }
                    }
                    _ => {}
                }
                if rate <= 0. {
                    rate = 8000.;
                }
                info.audio.push(AudioInfo {
                    codec: codec.into(),
                    profile,
                    sample_rate: rate.round() as u32,
                    channels,
                    channel_layout: channel_layout(channels),
                    extradata_hash: if t.private.is_empty() {
                        String::new()
                    } else {
                        hash(&t.private)
                    },
                });
            }
            _ => {}
        }
    }
    if info.duration <= 0. {
        info.duration = track_dur;
    }
    if info.video.is_none() {
        return Err("No video stream.".into());
    }
    Ok(info)
}

// ---------------------------------------------------------------------------
// AVI (RIFF)
// ---------------------------------------------------------------------------

fn le16(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([d[o], d[o + 1]])
}

fn le32(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

#[derive(Default)]
struct AviState {
    us_per_frame: u32,
    total_frames: u32,
    width: u32,
    height: u32,
    v_scale: u32,
    v_rate: u32,
    v_length: u32,
    v_handler: [u8; 4],
    v_compression: [u8; 4],
    audio: Vec<AudioInfo>,
}

fn avi_strl(body: &[u8], state: &mut AviState) {
    let mut p = body;
    let mut kind = [0u8; 4];
    let mut a_codec = 0u16;
    let mut a_channels = 0u32;
    let mut a_rate = 0u32;
    while p.len() >= 8 {
        let id = [p[0], p[1], p[2], p[3]];
        let size = le32(p, 4) as usize;
        let adv = 8 + size + (size & 1);
        if adv > p.len() {
            break;
        }
        let b = &p[8..8 + size];
        match &id {
            b"strh" if b.len() >= 36 => {
                kind.copy_from_slice(&b[0..4]);
                if &kind == b"vids" {
                    state.v_handler.copy_from_slice(&b[4..8]);
                    state.v_scale = le32(b, 20);
                    state.v_rate = le32(b, 24);
                    state.v_length = le32(b, 32);
                }
            }
            b"strf" if &kind == b"vids" && b.len() >= 20 => {
                state.v_compression.copy_from_slice(&b[16..20]);
                if state.width == 0 {
                    state.width = le32(b, 4);
                    state.height = le32(b, 8);
                }
            }
            b"strf" if &kind == b"auds" && b.len() >= 16 => {
                a_codec = le16(b, 0);
                a_channels = le16(b, 2) as u32;
                a_rate = le32(b, 4);
            }
            _ => {}
        }
        p = &p[adv..];
    }
    if &kind == b"auds" && a_rate > 0 {
        let codec = match a_codec {
            0x0001 => "pcm_s16le",
            0x0003 => "pcm_f32le",
            0x0055 => "mp3",
            0x2000 => "ac3",
            0x00ff | 0x706d => "aac",
            0x0161 => "wmav2",
            _ => "unknown",
        };
        state.audio.push(AudioInfo {
            codec: codec.into(),
            profile: String::new(),
            sample_rate: a_rate,
            channels: a_channels,
            channel_layout: channel_layout(a_channels),
            extradata_hash: String::new(),
        });
    }
}

fn avi_hdrl(body: &[u8], state: &mut AviState) {
    let mut p = body;
    while p.len() >= 8 {
        let id = [p[0], p[1], p[2], p[3]];
        let size = le32(p, 4) as usize;
        let adv = 8 + size + (size & 1);
        if adv > p.len() {
            break;
        }
        let b = &p[8..8 + size];
        if &id == b"avih" && b.len() >= 40 {
            state.us_per_frame = le32(b, 0);
            state.total_frames = le32(b, 16);
            state.width = le32(b, 32);
            state.height = le32(b, 36);
        } else if &id == b"LIST" && b.len() >= 4 && &b[0..4] == b"strl" {
            avi_strl(&b[4..], state);
        }
        p = &p[adv..];
    }
}

fn parse_avi(mut r: BufReader<File>, len: u64) -> Result<MediaInfo> {
    let mut state = AviState::default();
    let mut pos = 12u64;
    let mut found = false;
    let mut video_bytes = 0u64;
    while pos + 8 <= len {
        r.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 12];
        if r.read_exact(&mut h[..8]).is_err() {
            break;
        }
        let id = [h[0], h[1], h[2], h[3]];
        let size = le32(&h, 4) as u64;
        if &id == b"LIST" {
            if r.read_exact(&mut h[8..12]).is_err() {
                break;
            }
            if &h[8..12] == b"hdrl" && size >= 4 && size <= 16 << 20 {
                let mut buf = vec![0u8; (size - 4) as usize];
                r.read_exact(&mut buf).map_err(|e| e.to_string())?;
                avi_hdrl(&buf, &mut state);
                found = true;
            }
            if size < 4 {
                break;
            }
            pos = pos.saturating_add(8 + size + (size & 1));
        } else if &id == b"idx1" && size >= 16 {
            if size <= 128 << 20 {
                let mut buf = vec![0u8; size as usize];
                if r.read_exact(&mut buf).is_ok() {
                    for e in buf.chunks_exact(16) {
                        if &e[2..4] == b"dc" || &e[2..4] == b"db" {
                            video_bytes += le32(e, 12) as u64;
                        }
                    }
                }
            }
            break;
        } else {
            pos = pos.saturating_add(8 + size + (size & 1));
        }
    }
    if !found && state.width == 0 {
        return Err("Missing AVI header.".into());
    }
    let frames = if state.total_frames > 0 {
        state.total_frames
    } else {
        state.v_length
    };
    let (rate, fps, duration) = if state.v_scale > 0 && state.v_rate > 0 {
        let r = ratio(state.v_rate as u64, state.v_scale as u64);
        let f = state.v_rate as f64 / state.v_scale as f64;
        (
            r,
            f,
            if frames > 0 {
                frames as f64 * state.v_scale as f64 / state.v_rate as f64
            } else {
                0.
            },
        )
    } else if state.us_per_frame > 0 {
        let f = 1e6 / state.us_per_frame as f64;
        (
            rate_from_f64(f),
            f,
            if frames > 0 {
                frames as f64 * state.us_per_frame as f64 / 1e6
            } else {
                0.
            },
        )
    } else {
        ((0, 1), 0., 0.)
    };
    let codec = {
        let c = if state.v_compression != [0, 0, 0, 0] {
            state.v_compression
        } else {
            state.v_handler
        };
        video_codec(&c)
    };
    if state.width == 0 || state.height == 0 {
        return Err("No video stream.".into());
    }
    let bitrate = if duration > 0. && video_bytes > 0 {
        (video_bytes as f64 * 8. / duration).round() as u64
    } else {
        0
    };
    Ok(MediaInfo {
        duration,
        video: Some(VideoInfo {
            codec: codec.into(),
            profile: String::new(),
            pix_fmt: "yuv420p".into(),
            width: state.width,
            height: state.height,
            sar: (1, 1),
            fps,
            rate,
            frames: frames as u64,
            bitrate,
            field_order: "progressive".into(),
            color_primaries: "unknown".into(),
            color_transfer: "unknown".into(),
            color_space: "unknown".into(),
            color_range: "unknown".into(),
            extradata_hash: String::new(),
        }),
        audio: state.audio,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be_box(typ: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(typ);
        v.extend_from_slice(body);
        v
    }

    fn full_box(typ: &[u8; 4], version: u8, body: &[u8]) -> Vec<u8> {
        let mut b = vec![version, 0, 0, 0];
        b.extend_from_slice(body);
        be_box(typ, &b)
    }

    fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
        parts.iter().flatten().copied().collect()
    }

    fn sample_mp4(fourcc: &[u8; 4], extra: &[u8], sample_size: u32, sample_count: u32) -> Vec<u8> {
        let mut entry = vec![0u8; 78];
        entry[24..26].copy_from_slice(&(1920u16).to_be_bytes());
        entry[26..28].copy_from_slice(&(1080u16).to_be_bytes());
        entry.extend_from_slice(extra);
        let entry = be_box(fourcc, &entry);
        let mut stsd_body = 1u32.to_be_bytes().to_vec();
        stsd_body.extend_from_slice(&entry);
        let stsd = full_box(b"stsd", 0, &stsd_body);
        let stts = full_box(
            b"stts",
            0,
            &cat(&[
                1u32.to_be_bytes().to_vec(),
                sample_count.to_be_bytes().to_vec(),
                1001u32.to_be_bytes().to_vec(),
            ]),
        );
        let stsz = full_box(
            b"stsz",
            0,
            &cat(&[
                sample_size.to_be_bytes().to_vec(),
                sample_count.to_be_bytes().to_vec(),
            ]),
        );
        let stbl = be_box(b"stbl", &cat(&[stsd, stts, stsz]));
        let minf = be_box(b"minf", &stbl);
        let hdlr = full_box(
            b"hdlr",
            0,
            &cat(&[vec![0u8; 4], b"vide".to_vec(), vec![0u8; 12]]),
        );
        let mdhd = full_box(
            b"mdhd",
            0,
            &cat(&[
                0u32.to_be_bytes().to_vec(),
                0u32.to_be_bytes().to_vec(),
                24000u32.to_be_bytes().to_vec(),
                (sample_count * 1001).to_be_bytes().to_vec(),
                vec![0u8; 4],
            ]),
        );
        let mdia = be_box(b"mdia", &cat(&[mdhd, hdlr, minf]));
        let trak = be_box(b"trak", &mdia);
        let mvhd = full_box(
            b"mvhd",
            0,
            &cat(&[
                vec![0u8; 8],
                1000u32.to_be_bytes().to_vec(),
                ((sample_count as u64 * 1001 * 1000 / 24000) as u32)
                    .to_be_bytes()
                    .to_vec(),
                vec![0u8; 80],
            ]),
        );
        cat(&[
            be_box(b"ftyp", b"isom\0\0\0\0isom"),
            be_box(b"moov", &cat(&[mvhd, trak])),
        ])
    }

    fn write_temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("vsr-media-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn reads_hevc_mp4_headers() {
        // Minimal hvcC: Main 10, 4:2:0, 10-bit
        let mut hvcc = vec![1u8, 0x02];
        hvcc.extend_from_slice(&[0u8; 4]);
        hvcc.extend_from_slice(&[0x80, 0, 0, 0, 0, 0]);
        hvcc.push(93);
        hvcc.extend_from_slice(&[0u8; 7]);
        hvcc[16] = 1;
        hvcc[17] = 2;
        hvcc.extend_from_slice(&[0u8; 2]);
        hvcc.push(3);
        hvcc.push(0);
        let data = sample_mp4(b"hvc1", &be_box(b"hvcC", &hvcc), 5000, 48);
        let path = write_temp("hevc.mp4", &data);
        let info = probe_path(&path).unwrap();
        let v = info.video().unwrap();
        assert_eq!(v.codec, "hevc");
        assert_eq!(v.profile, "Main 10");
        assert_eq!(v.pix_fmt, "yuv420p10le");
        assert_eq!((v.width, v.height), (1920, 1080));
        assert_eq!(v.frames, 48);
        assert!((v.fps - 23.976).abs() < 0.01, "fps {}", v.fps);
        assert_eq!(v.rate, (24000, 1001));
        assert!((info.duration - 2.002).abs() < 0.01);
        assert!((v.bitrate as f64 - 959041.0).abs() < 2.0, "bitrate {}", v.bitrate);
    }

    #[test]
    fn reads_avc_mp4_headers() {
        let avcc = [
            1u8, 0x64, 0x00, 0x28, 0xff, 0xe1, 0x00, 0x09, 0x67, 0x64, 0x00, 0x28, 0xac, 0xd9,
            0x40, 0x78, 0x02, 0x27, 0xe5, 0xc0, 0x44, 0x00, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00,
            0x03, 0x00, 0xf0, 0x3c, 0x60, 0xc6, 0x58, 0x01, 0x00, 0x04, 0x68, 0xef, 0x3c, 0xb0,
        ];
        let data = sample_mp4(b"avc1", &be_box(b"avcC", &avcc), 1000, 48);
        let path = write_temp("avc.mp4", &data);
        let info = probe_path(&path).unwrap();
        let v = info.video().unwrap();
        assert_eq!(v.codec, "h264");
        assert_eq!(v.profile, "High");
        assert_eq!(v.pix_fmt, "yuv420p");
        assert_ne!(v.field_order, "tt");
        assert_eq!(v.extradata_hash, hash(&avcc));
    }

    fn ebml(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        let n = body.len();
        if n < 0x7f {
            v.push(0x80 | n as u8);
        } else if n < 0x3fff {
            v.push(0x40 | (n >> 8) as u8);
            v.push((n & 0xff) as u8);
        } else {
            v.push(0x20 | (n >> 16) as u8);
            v.push(((n >> 8) & 0xff) as u8);
            v.push((n & 0xff) as u8);
        }
        v.extend_from_slice(body);
        v
    }

    fn mkv_sample() -> Vec<u8> {
        let header = ebml(&[0x1A, 0x45, 0xDF, 0xA3], b"");
        let info = ebml(
            &[0x15, 0x49, 0xA9, 0x66],
            &cat(&[
                ebml(&[0x2A, 0xD7, 0xB1], &1_000_000u32.to_be_bytes()),
                ebml(&[0x44, 0x89], &48_000.0f64.to_be_bytes()),
            ]),
        );
        let video = ebml(
            &[0xE0],
            &cat(&[
                ebml(&[0xB0], &1920u16.to_be_bytes()),
                ebml(&[0xBA], &1080u16.to_be_bytes()),
                ebml(&[0x9A], &[2u8]),
            ]),
        );
        let track = ebml(
            &[0xAE],
            &cat(&[
                ebml(&[0xD7], &[1u8]),
                ebml(&[0x73, 0xC5], &[7u8]),
                ebml(&[0x83], &[1u8]),
                ebml(&[0x86], b"V_MPEGH/ISO/HEVC"),
                ebml(&[0x23, 0xE3, 0x83], &41_708_333u32.to_be_bytes()),
                video,
            ]),
        );
        let tracks = ebml(&[0x16, 0x54, 0xAE, 0x6B], &track);
        let tags = ebml(
            &[0x12, 0x54, 0xC3, 0x67],
            &ebml(
                &[0x73, 0x73],
                &cat(&[
                    ebml(&[0x63, 0xC0], &ebml(&[0x63, 0xC5], &[7u8])),
                    ebml(
                        &[0x67, 0xC8],
                        &cat(&[
                            ebml(&[0x45, 0xA3], b"NUMBER_OF_FRAMES"),
                            ebml(&[0x44, 0x87], b"48"),
                        ]),
                    ),
                ]),
            ),
        );
        let cluster = ebml(
            &[0x1F, 0x43, 0xB6, 0x75],
            &ebml(&[0xE7], &0u32.to_be_bytes()),
        );
        let segment = ebml(
            &[0x18, 0x53, 0x80, 0x67],
            &cat(&[info, tracks, cluster, tags]),
        );
        cat(&[header, segment])
    }

    #[test]
    fn reads_matroska_headers() {
        let data = mkv_sample();
        let path = write_temp("sample.mkv", &data);
        let info = probe_path(&path).unwrap();
        assert!((info.duration - 48.0).abs() < 0.001);
        let v = info.video().unwrap();
        assert_eq!(v.codec, "hevc");
        assert_eq!((v.width, v.height), (1920, 1080));
        assert_eq!(v.frames, 48);
        assert!((v.fps - 23.976).abs() < 0.01, "fps {}", v.fps);
        assert_eq!(v.field_order, "progressive");
    }

    #[test]
    fn converts_rates_to_small_rationals() {
        assert_eq!(ratio_float(23.976023976), (24000, 1001));
        assert_eq!(ratio_float(29.97002997), (30000, 1001));
        assert_eq!(ratio_float(25.0), (25, 1));
        assert_eq!(ratio(60_000, 1001), (60000, 1001));
    }
}
