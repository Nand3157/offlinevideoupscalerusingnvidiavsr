# VSR Studio

A native Rust and GPUI Windows desktop app for locally upscaling DRM-free videos with NVIDIA RTX Video Super Resolution through rigaya's NVEncC.

[Download Windows builds](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases) · [Changelog](CHANGELOG.md) · [Setup and build guide](gpui-desktop/README.md)

## Features

- Batch queue with reordering, previews and per-file output paths
- HEVC and AV1 encoding controls, aspect ratio, audio and color settings
- Scene detection, deinterlacing, denoising, debanding and quality metrics
- Synchronized frame comparison, zoom and fullscreen
- Video combining, presets, GPU telemetry and runtime checks
- Optional NVEncC and FFmpeg/ffprobe downloads in the Windows installer

Video processing stays local. Tool downloads require internet access. RTX VSR requires a supported NVIDIA GPU, driver and NVEncC build.

## Build

Install stable Rust and Visual Studio 2022 C++ Build Tools with the Windows SDK. From `gpui-desktop` run

```powershell
.\build-windows.cmd test --locked
.\build-windows.cmd build --release --locked
```

See the [build guide](gpui-desktop/README.md) for packaging and troubleshooting.
