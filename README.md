# VSR Studio

See the [changelog](CHANGELOG.md) for version history and [GitHub Releases](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases) for Windows downloads.

## Native GPUI edition

The [GPUI edition](gpui-desktop/README.md) is a native Rust Windows application without TypeScript or a WebView. Version 3.0.0 provides a per-user installer and portable build through GitHub Releases. The previous Tauri edition remains available below.

## Rust and Material UI edition

The [Rust desktop edition](rust-desktop/README.md) uses Tauri, React and Material UI. Download Windows installers and portable builds from [GitHub Releases](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases). Video quality analysis adds scene detection, per-scene quality, deinterlacing, denoising, debanding and SSIM/PSNR. The comparison viewer includes synchronized zoomable playback. Export & performance includes GPU telemetry, recommendations, size estimates, presets, history and VSR benchmarking. The comparison viewer supports fullscreen, side-by-side and wipe views. The original Python edition remains available below.

NVEncC and the GPU determine video encoding throughput. The Rust edition changes the desktop application runtime.

## Windows installer

For the Python edition, download `VSR-Studio-Setup-1.0.4.exe` from [GitHub Releases](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases) to install for the current user. The installer uses the local application data Programs folder and adds a Start menu shortcut and an uninstall entry. A desktop shortcut is optional. NVIDIA drivers and optional FFmpeg tools are configured separately.

## Download NVEncC

Open Tool settings and select Download official NVEncC. The app looks up the latest rigaya NVEnc x64 release on GitHub, shows its download size, verifies the SHA-256 digest supplied by GitHub, and extracts the complete archive under the current user's local application data folder. It then configures the executable path and runs checks. Internet access is needed for this optional download. Videos are never uploaded. You can also browse to an existing installation.

The app bundles 7-Zip 25.01 for BCJ2 archive support. Its license is in `vendor/7zip/License.txt` and is installed under `licenses/7-Zip`. Corresponding 7-Zip source is available from the [upstream release](https://github.com/ip7z/7zip/releases/tag/25.01).

To rebuild, install Inno Setup 6, run `build.ps1` to produce the application executable, then run `build-installer.ps1` in PowerShell.

## Windows executable

Build the Python edition locally or download its portable executable from [GitHub Releases](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases). No Python installation is needed to run the executable. Configure NVEncC and optional FFmpeg tools in Tool settings, or place them in a `tools` folder beside the executable. NVIDIA drivers and the required NVEncC runtime DLLs remain external prerequisites.

To rebuild on Windows, run `powershell -ExecutionPolicy Bypass -File .\build.ps1` from this folder. The resulting single-file GUI executable is written to `dist\VSR Studio.exe`.

A local Windows desktop GUI for rigaya's NVEncC. It queues DRM-free videos, runs RTX Video Super Resolution and exports to MKV or MP4. Video files and frames stay on the local machine.

## Requirements

- Windows x64 and Python 3.11 or 3.12
- An NVIDIA RTX GPU and a current NVIDIA driver. NVEnc's documentation lists Turing or newer and driver 550.58 or newer for NGX VSR. Check the release notes for your chosen build.
- A recent [NVEnc release](https://github.com/rigaya/NVEnc/releases) with NVEncC64.exe and NGX VSR support
- Optional [FFmpeg](https://ffmpeg.org/download.html) with ffprobe for metadata and ffmpeg for frame comparison

Extract the complete NVEnc release into a folder. Keep its supplied DLLs with the executable. Depending on the build and VSR mode, additional NVIDIA VFX SDK runtime components such as `nvngx_vsr.dll` may be required. The app checks for `NVEncNVSDKNGX.dll` and `nvngx_vsr.dll` beside the executable and in its subfolders. Obtain compatible runtime files from the vendor or the release instructions. Avoid downloading individual DLLs from third-party DLL sites.

## Run

From PowerShell in this folder

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe app.py
```

Tool settings detects executables on PATH, in the working directory, its tools folder or Downloads. Browse to configure paths and run checks. Settings are stored in the current user's Qt settings.

## Workflow

1. Drop files or folders onto the window, or use Add videos / Add folder. Folder imports include subfolders.
2. Select a queue row to preview a short clip, copy its full-export command or compare frames after a successful export. Hover over the Video column for source metadata. Install ffprobe to enable probing.
3. Choose dimensions, filter, codec, VBR quality, optional bitrate cap and audio handling. Lower VBR quality values generally produce larger files. AV1 encoding requires a GPU with AV1 encoding support.
4. Edit the Output cell to choose a new MP4 or MKV path. The default is an MKV beside the source. Existing destinations are rejected.
5. Export the queue. Pause queue stops scheduling after the current job finishes. Cancel stops the current process and clears remaining work.

Preview uses NVEncC seek and seekto. Keyframe seeking may be approximate. Comparison extracts the source at the requested preview start and the output at its beginning, or the first frame of each full export. HDR frames may look different in the SDR image viewer.

## Troubleshooting

- **VSR fails to initialize** — Run Tool settings checks, update the driver, check the NVEnc release's NGX requirements and DLL placement, then try a short preview. Use Lanczos for testing switches the filter for the next attempt. Lanczos and NPP linear may require the NPP DLLs described in the NVEnc documentation.
- **GPU or driver missing** — Check the NVIDIA driver installation and run `nvidia-smi` locally. DLL presence alone does not establish VSR support.
- **AV1 fails** — Check the GPU's NVENC capabilities and try HEVC 10-bit.
- **Audio copy fails** — Some audio formats cannot be muxed into MP4. Try MKV or Encode AAC.
- **HDR differences** — Preservation requests source color tags and copies static HDR metadata where supported. It does not guarantee preservation of dynamic HDR or Dolby Vision. Additional HDR filters such as TrueHDR can change transfer characteristics and require explicit color settings.
- **Output failure** — Check free space and directory permissions. Each job writes a uniquely named partial file in the destination directory and renames it only after success. Failed and cancelled partials are removed when possible.

See [NVEncC options](https://github.com/rigaya/NVEnc/blob/master/NVEncC_Options.en.md) for supported flags and version-specific filter parameters. The log shows the exact command used for each temporary output.

## Tests

```powershell
python -m unittest discover -s tests
```

The unit tests exercise command construction and validation without a GPU. A real export requires a compatible local NVEncC installation and hardware.
