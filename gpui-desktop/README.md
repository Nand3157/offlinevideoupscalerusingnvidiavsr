# VSR Studio GPUI

Native Windows desktop edition written in Rust with GPUI. The application renders its interface directly with GPUI and runs NVEncC and FFmpeg locally. File details, durations, frame rates and frame counts are read by a built-in Rust media reader.

The interface uses a glass look with four themes: Midnight, Ember, Lagoon and Frost. Use the theme button in the header to switch between them.

## Install

Download the GPUI setup or portable ZIP from [GitHub Releases](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases). Setup installs for the current user under Local AppData and offers optional NVEncC and FFmpeg downloads. An internet connection is needed for these downloads. The portable edition can download or locate the same tools from **Tools**.

The installer opens a separate tool setup window with status, progress and **Cancel download**. Cancelling stops the optional download and leaves the app installed. Retry later from **Tools**.

Use a supported NVIDIA RTX GPU and current NVIDIA driver for NGX VSR. In **Tools**, run the runtime checks and test a short preview. DLL discovery alone cannot establish that VSR works. If initialization fails, check the process log, install a current NVEncC release with its accompanying DLLs, update the NVIDIA driver, or select **Use Lanczos for testing**.

## Workflow

1. Add videos or folders in **Queue**, then reorder the entries and select an output path for each job.
2. Choose resolution, aspect handling, resize filter, codec, rate control, audio and other export settings in **Export settings**. A lower VBR quality value generally retains more detail.
3. Use **Preview clip** to test a segment, or export the pending queue. Jobs write to a temporary file beside the target and publish only on success. Existing output files are never overwritten; if the output name is taken, a numbered name such as `clip (2).mp4` is used instead.
4. Use **Compare** for synchronized frame extraction, stepping, zoom and fullscreen. Playback samples frames at approximately five updates per second and depends on extraction speed.
5. Use **Combine** to join completed outputs in queue order. Stream copy requires compatible streams. Normalization re-encodes SDR video.

In **Export settings**, click the width or height field to type a value and press Enter. With aspect fitting enabled, the other dimension follows the selected video's display ratio. Resolution presets fit within their bounds for each source. This uses the built-in media reader.

Use **Auto** beside supported quality controls or **Auto all video quality** for source-based settings. Automatic denoising and debanding use conservative bitrate heuristics. Automatic scene quality scans each full export and requires FFmpeg.

The queue shows an estimated export time for each video and for the whole queue, based on earlier exports with the same settings on this computer. It appears after the first finished export.

The scene detection threshold controls sensitivity. Higher values detect fewer cuts. When a scan finds more than 200 scenes, closely spaced cuts are grouped into up to 200 editable quality zones. Scans decode and resize on the NVIDIA GPU when the FFmpeg build supports it, fall back to software decoding otherwise, and show progress with an estimated time left for long videos.

**Video quality** includes scene detection, per-scene quality, deinterlacing, denoising (fast HQDN3D or High NLMeans), debanding and SSIM/PSNR against a scaled reference. **Performance** shows GPU telemetry, benchmarks and export history. **Presets** has built-in content presets (Anime, Film, Old / DVD, Screen capture) and stores or imports settings. All processing stays on the computer. Tool downloads contact the named distributors.

## Build

Use 64-bit Windows, a current stable Rust toolchain, and Visual Studio 2022 C++ Build Tools with the Windows SDK. From this directory run:

```powershell
.\build-windows.cmd test --locked
.\build-windows.cmd build --release --locked
```

The executable is `target\release\vsr-studio-gpui.exe`. To build the installer, install Inno Setup 6 and compile `installer.iss` with `ISCC.exe`. Override `AppExe` and `OutputPath` using Inno Setup's `/D` options if needed.

GPUI 0.3.0 and its macros are vendored with small stable-Rust compatibility changes. Their licenses are included under `vendor`. The bundled 7-Zip extractor is covered by `vendor/7zip/License.txt`.

## Troubleshooting

- **NVEncC missing** — download it in Tools or browse to `NVEncC64.exe`. Keep the release's DLLs next to the executable.
- **NGX initialization fails** — check the RTX GPU and driver, confirm the NVEncC build includes NGX VSR support, and try the Lanczos fallback.
- **FFmpeg unavailable** — configure `ffmpeg.exe`. Frame comparison, scene analysis, quality metrics and combining require it.
- **Output already exists** — select a new filename. Check write access to the output folder and available disk space.
- **Download fails** — check internet access and retry from Tools. Installer download errors are recorded in `%LOCALAPPDATA%\VSR Studio\tool-install-error.txt`.
- **Unexpected crash** — check `%LOCALAPPDATA%\VSR Studio\gpui-crash.log` for a Rust panic report, if one was recorded.
