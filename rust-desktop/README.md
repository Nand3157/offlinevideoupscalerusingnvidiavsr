# VSR Studio for Rust

Version 2.7.0 is the Windows desktop edition. Select the information icon in the app header for version, requirements and privacy details. The palette icon switches between Studio dark, Daylight, Graphite and Violet. The app remembers your selection.

## What it does

- Runs local NVEncC exports with RTX VSR, Lanczos or NPP resizing.
- Queues videos and folders, supports preview clips and compares source and output frames.
- Offers HEVC and AV1 settings, audio copy or AAC, and color metadata preservation.
- Downloads the official NVEncC archive on request and verifies its SHA-256 digest.
- Shows process logs and progress. Pause takes effect between jobs.

## Install

Download the installer or portable ZIP from [GitHub Releases](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases). Extract the entire portable ZIP and run `VSR Studio.exe`. Keep the included `7zip` directory beside the portable executable.

Windows x64 and Microsoft Edge WebView2 Runtime are required. RTX VSR needs a compatible NVIDIA GPU and driver. Open Tool settings to download NVEncC or select an existing installation. Configure ffmpeg and ffprobe for frame comparison and metadata.

The Windows installer offers an optional local tool setup window after installing the app. Select NVEncC and/or the FFmpeg Essentials bundle, which includes ffprobe. Existing configured paths are detected and left unchanged unless selected. Downloads require internet access and are stored under the current user's Local AppData. Silent installations skip the prompt. You can also download tools later from Tool settings.

## Implementation

Export settings include MKV and MP4 containers, aspect-ratio preservation or stretching, a VBR quality slider, bitrate VBR and CBR, HEVC and AV1, and 8-bit or 10-bit output. Advanced encoding exposes presets, multipass, adaptive quantization, lookahead, GOP length, subtitle and chapter copying. Select the information button beside a setting to read its help.

Preserve aspect ratio fits the image within the requested bounds. The resulting dimensions can be smaller than the preset. Changing the container updates pending output paths. Subtitle and audio compatibility depends on the container.

Rust manages local processes, file operations and downloads. Tauri hosts the React and Material UI interface. NVEncC performs the actual encoding, so changing the desktop runtime alone does not guarantee faster exports.

This desktop edition uses Tauri 2, Rust, React, and Material UI. It runs NVEncC locally and keeps the original Python edition in the repository.

## Build on Windows

Install Rust with the MSVC toolchain, Node.js, Visual Studio 2022 C++ Build Tools with the Windows SDK, and Microsoft Edge WebView2 Runtime.

From this directory

```powershell
npm ci
.\build-windows.cmd test
.\build-windows.cmd
```

The release executable is in `src-tauri/target/release`. The NSIS installer is in `src-tauri/target/release/bundle/nsis`. For development, initialize the Visual Studio x64 developer environment and run `npm run tauri dev`.

On systems with Windows Controlled Folder Access, Cargo may be unable to write inside Documents. Copy the repository to a writable location under Local AppData and build there if this occurs. Keep the top-level `vendor/7zip` directory alongside `rust-desktop`.

## Usage

Open Tool settings to configure NVEncC, ffmpeg and ffprobe, or download the official NVEncC x64 release. Downloads are verified against the SHA-256 digest provided by GitHub and extracted locally using the bundled 7-Zip. Internet access is only needed for this optional download.

Add files or folders, choose export settings, and export the queue. Pause takes effect between jobs. Preview and compare frames after a successful export. Output files are written to unique partial paths and published without overwriting an existing file.

The comparison viewer requires ffmpeg and ffprobe. It offers side-by-side, wipe, source-only and output-only views, a frame timeline, synchronized zoom and pan, and fullscreen. Use Left and Right to step one frame, Shift with an arrow to step ten, Home and End to jump, and F to toggle fullscreen. Adjust the source sync offset if a preview seek lands near a keyframe. Variable-frame-rate sources may require manual alignment.

Open Export & performance for the GPU dashboard, source-based recommendations, estimated output size, reusable JSON presets, local export history and a VSR benchmark. Benchmarking runs four short temporary exports at quality levels 1–4 and removes the clips afterward. GPU telemetry requires `nvidia-smi`. Quality-mode size estimates are heuristic and depend on video content.

## Video quality

The default profile uses HEVC 10-bit, Quality VBR 18, P6, spatial AQ and a 16-frame lookahead. RTX VSR strength starts at 0.7. Quick quality profile offers Natural, Maximum detail, Gentle VSR and Faster preview settings. Profiles disable denoising and debanding to preserve texture. Existing scene zones retain their own quality values. Higher encoding quality can increase file size and processing time.

If the result looks overprocessed, try Gentle VSR and compare a short preview at the same frame. If motion shows compression artifacts, try Maximum detail or lower the VBR quality value. Source compression, scaling ratio and display HDR handling can also affect appearance.

The Video quality filters section exposes BWDIF deinterlacing, HQDN3D noise reduction and NVEncC debanding. Automatic deinterlacing uses interlaced frame flags. Explicit field order processes every frame. Strong filters can remove fine detail.

Select a queued source and open Video quality analysis to detect cuts with FFmpeg. Higher thresholds generally produce fewer cuts. Adjust each scene's Quality VBR value and apply the zones. NVEncC's dynamic rate control applies them to the matching source during full exports. Preview clips use the global setting. Scans decode the entire source and are limited to 200 scenes.

After an export or preview, measure SSIM and PSNR against a Lanczos-scaled source reference for up to 120 seconds. These metrics require aligned frames and measure reference similarity, which may penalize VSR enhancements. The comparison viewer can also render a local 10-second, reduced-resolution synchronized playback proxy with zoom. Playback rendering requires an FFmpeg build with libx264. Use the frame viewer for detailed inspection.

FFmpeg and ffprobe are required for analysis. Filters and dynamic rate control depend on the installed NVEncC version. See the [NVEncC option reference](https://github.com/rigaya/NVEnc/blob/master/NVEncC_Options.en.md) and [FFmpeg filter reference](https://ffmpeg.org/ffmpeg-filters.html).

## Combine exports

Open Arrange & combine to move queue entries up or down. After full exports finish, select the completed videos and save a combined MKV or MP4. Stream copy preserves the encoded streams when their parameters match. Normalize SDR handles differing dimensions and frame rates by re-encoding to the first video's size and frame rate with H.264 and AAC. It uses the first audio track or silence and does not support HDR or Dolby Vision. Normalization requires FFmpeg with libx264. Original files are retained.

NVEncC and the NVIDIA GPU perform video encoding. Rust reduces the amount of runtime infrastructure in the desktop application; encoding throughput depends on the GPU, source, filters and encoder settings.

7-Zip 25.01 is distributed with its license in `../vendor/7zip/License.txt`. See the [corresponding upstream source release](https://github.com/ip7z/7zip/releases/tag/25.01).
