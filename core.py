"""Local process arguments, probing and diagnostics for the desktop application."""
from __future__ import annotations

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import uuid
from dataclasses import dataclass

EXTENSIONS = {".mp4", ".mkv", ".mov", ".webm"}
HIDDEN = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0


def run(args, timeout=20):
    return subprocess.run([str(a) for a in args], capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=timeout,
                          creationflags=HIDDEN)


def discover(name):
    found = shutil.which(name)
    if found:
        return found
    app_dir = Path(sys.executable).parent if getattr(sys, "frozen", False) else Path(__file__).resolve().parent
    for base in (app_dir, app_dir / "tools", Path.cwd(), Path.cwd() / "tools", Path.home() / "Downloads"):
        candidate = base / name
        if candidate.is_file():
            return str(candidate.resolve())
    return ""


def probe(exe, source):
    if not exe:
        return {}
    p = run([exe, "-v", "error", "-show_streams", "-show_format", "-of", "json", source])
    if p.returncode:
        raise RuntimeError(p.stderr.strip() or "ffprobe failed")
    data = json.loads(p.stdout)
    streams = data.get("streams", [])
    video = next((s for s in streams if s.get("codec_type") == "video"), {})
    rate = video.get("avg_frame_rate", "0/1").split("/")
    try:
        fps = float(rate[0]) / float(rate[1])
    except (ValueError, IndexError, ZeroDivisionError):
        fps = 0
    return dict(width=video.get("width"), height=video.get("height"),
                codec=video.get("codec_name"), fps=fps,
                duration=float(data.get("format", {}).get("duration") or 0),
                primaries=video.get("color_primaries"), transfer=video.get("color_transfer"),
                matrix=video.get("color_space"),
                audio=sum(s.get("codec_type") == "audio" for s in streams))


def preflight(enc):
    lines = []
    if not enc or not Path(enc).is_file():
        lines.append("NVEncC executable missing. Configure its path in Settings.")
    else:
        for flag in ("--version", "--check-device", "--check-hw"):
            try:
                p = run([enc, flag])
                lines.append(f"{flag} (exit {p.returncode})\n{(p.stdout + p.stderr).strip()[:5000]}")
            except Exception as exc:
                lines.append(f"{flag}: {exc}")
        folder = Path(enc).parent
        for name in ("NVEncNVSDKNGX.dll", "nvngx_vsr.dll"):
            hits = list(folder.rglob(name))
            lines.append(f"{name}: {hits[0] if hits else 'not found beside NVEncC'}")
    try:
        p = run(["nvidia-smi", "--query-gpu=name,driver_version", "--format=csv,noheader"])
        lines.append("GPU / driver: " + (p.stdout.strip() or p.stderr.strip()))
    except Exception:
        lines.append("nvidia-smi unavailable. Install a current NVIDIA driver and check Device Manager.")
    lines.append("DLL presence alone cannot confirm VSR initialization. Test a short preview on a supported RTX GPU.")
    return "\n\n".join(lines)


def av1_support(enc):
    """Return None when the installed build cannot report capabilities."""
    if not enc or not Path(enc).is_file():
        return None
    try:
        p = run([enc, "--check-features"])
        output = p.stdout + p.stderr
        if p.returncode:
            return None
        if re.search(r"\bAV1\b", output, re.I):
            return True
        if re.search(r"\bHEVC\b", output, re.I) and re.search(r"H\.?264|AVC", output, re.I):
            return False
    except Exception:
        pass
    return None


@dataclass
class Options:
    width: int = 3840
    height: int = 2160
    algorithm: str = "ngx-vsr"
    quality: int = 4
    strength: float = 1.0
    codec: str = "hevc"
    cq: float = 23
    maxrate: int = 0
    audio: str = "copy"
    preserve: bool = True
    preview: bool = False
    start: float = 0
    length: float = 20


def command(enc, source, target, opt: Options, metadata=None):
    if not (2 <= opt.width <= 16384 and 2 <= opt.height <= 16384
            and opt.width % 2 == 0 and opt.height % 2 == 0):
        raise ValueError("Output dimensions must be even and between 2 and 16384.")
    resize = f"algo={opt.algorithm}"
    if opt.algorithm == "ngx-vsr":
        resize += f",vsr-quality={opt.quality},vsr-strength={opt.strength:g}"
    args = [enc, "--avsw", "-i", source, "--output-res", f"{opt.width}x{opt.height}",
            "--vpp-resize", resize, "-c", opt.codec]
    if opt.codec == "hevc":
        args += ["--profile", "main10", "--output-depth", "10"]
    else:
        args += ["--output-depth", "10"]
    args += ["--vbr", "0", "--vbr-quality", str(opt.cq)]
    if opt.maxrate:
        args += ["--max-bitrate", str(opt.maxrate)]
    args += ["--audio-copy"] if opt.audio == "copy" else ["--audio-codec", "aac"]
    if opt.preserve:
        args += ["--colorprim", "auto", "--transfer", "auto", "--colormatrix", "auto",
                 "--max-cll", "copy", "--master-display", "copy"]
    if opt.preview:
        args += ["--seek", str(opt.start), "--seekto", str(opt.start + opt.length)]
    args += ["-o", target]
    return args


def display_command(args):
    return subprocess.list2cmdline([str(a) for a in args])


def partial_path(target):
    p = Path(target)
    return str(p.with_name(f".{p.stem}.{uuid.uuid4().hex}.partial{p.suffix}"))


def validate_target(target):
    p = Path(target)
    if p.suffix.lower() not in {".mp4", ".mkv"}:
        raise ValueError("Output must be MP4 or MKV.")
    if p.exists():
        raise ValueError("Output already exists. Choose a new filename.")
    if not p.parent.is_dir() or not os.access(p.parent, os.W_OK):
        raise ValueError("Output directory does not exist or is not writable.")


def parse_progress(text):
    percent = re.search(r"(\d+(?:\.\d+)?)\s*%", text)
    fps = re.search(r"(\d+(?:\.\d+)?)\s*fps", text, re.I)
    eta = re.search(r"ETA\s*[:=]?\s*([\d:]+)", text, re.I)
    bitrate = re.search(r"(\d+(?:\.\d+)?)\s*(?:kbits/s|kbps)", text, re.I)
    size = re.search(r"(\d+(?:\.\d+)?)\s*(?:MB|MiB)", text, re.I)
    return (float(percent[1]) if percent else None,
            f"{fps[1]} fps" if fps else "", f"ETA {eta[1]}" if eta else "",
            f"{bitrate[1]} kb/s" if bitrate else "", f"{size[1]} MB" if size else "")


def extract_frame(ffmpeg, source, seconds, destination):
    p = run([ffmpeg, "-v", "error", "-ss", str(seconds), "-i", source,
             "-frames:v", "1", "-vf", "scale=960:-2", "-y", destination], timeout=60)
    if p.returncode:
        raise RuntimeError(p.stderr.strip() or "Frame extraction failed")
