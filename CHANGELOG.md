# Changelog

Changes to VSR Studio are listed by release. Windows installers and portable builds are available on [GitHub Releases](https://github.com/Nand3157/offlinevideoupscalerusingnvidiavsr/releases).

## [3.0.5]

- Rebuilt the interface for easier use: grouped sidebar, clear sections for export and quality settings, card rows and a status bar that only shows progress while a task runs.
- Added a glass look with four themes: Midnight, Ember, Lagoon and Frost. Use the theme button in the header to switch.
- Added smooth motion: page fade and slide, theme fade, queue card and status fade, compare frame fade, a pulsing busy dot and a smooth progress bar.
- Replaced number steppers with sliders for VSR quality, strength, VBR quality, bitrate, lookahead, GOP, audio bitrate, denoise, debanding, scene threshold and preview range.
- Fixed the export progress bar getting stuck at 99%. Export frame count, speed and time left now come from the NVEncC log.
- Frame comparison now shows the full video length and has a position slider to jump to any frame.
- Fixed the frame comparison layout so the Source and Output images sit side by side and stay aligned.
- Hidden settings that do not apply to the current mode, for example bitrate fields in Quality VBR mode.
- The header now shows the app version from the build.

## [3.0.4]

- Added an estimated export time for each queued video and the whole queue, based on earlier export speeds on this computer.
- Added built-in content presets: Anime, Film, Old / DVD and Screen capture.
- Added a High quality NLMeans noise reduction mode beside the fast HQDN3D filter.
- Exports no longer stop on an existing output name; a numbered name such as clip (2).mp4 is used instead.
- Export targets now reject sizes above 8192 pixels per side with a clear message.
- Exports try NVIDIA hardware decoding first and fall back to software decoding automatically.
- Scene scans are cached per file and settings, so repeat scans of long videos and VSR benchmarks skip the scan.
- Changed default export settings for faster encoding: preset P5, lookahead 8, and temporal AQ on. Every encoder option stays adjustable in Export settings.
- Sped up scene detection with NVIDIA GPU decoding and resizing, and added progress, percentage and time left to scene scans for long videos.

- Replaced ffprobe with a built-in Rust media reader for MP4, MOV, MKV, WebM and AVI files. File details, durations, frame rates, frame counts, colour data and stream matching no longer need an external tool.

## [3.0.3]

- Fixed scene scans failing when more than 200 scenes are detected by grouping closely spaced cuts into editable quality zones.
- Added an adjustable scene detection threshold for manual and automatic scans.

## [3.0.2]

- Moved file dialogs and folder scanning off the GPUI thread to address crashes when adding videos.
- Added per-setting automatic quality controls and an automatic quality preset.
- Added typed width and height fields with source aspect-ratio fitting.
- Added a local panic log for diagnosing unexpected crashes.

## [3.0.1]

- Removed the retired Python and Tauri editions from the default branch. The native GPUI edition is now the sole application.

## [3.0.1]

- Added a tool setup window with download progress, status and cancellation during Windows installation.
- Cancelled optional downloads can be retried from Tools after installation.

## [3.0.0]

- Added a native Rust desktop edition using GPUI, with four themes and no React or WebView requirement.
- Added native queue, export, quality, comparison, combining, performance, preset and tool panels.
- Added per-user setup and portable Windows builds, with optional NVEncC and FFmpeg/ffprobe downloads during setup.
- Added runtime diagnostics and a one-click Lanczos fallback for VSR testing.
- Kept the Tauri/Material UI edition available in `rust-desktop`.

## [2.7.0]

- Added an Arrange & combine panel for reordering the queue and joining completed exports.
- Added fast stream copying for matching exports and SDR normalization for mixed sizes and frame rates.
- Moved Windows downloads to GitHub Releases and removed published binaries from the repository tree.

## [2.6.0]

- Added optional NVEncC and FFmpeg/ffprobe downloads during Windows installation.
- Added FFmpeg/ffprobe downloads to Tool settings and automatic path saving in the setup wizard.

## [2.5.1]

- Added Natural, Maximum detail, Gentle VSR and Faster preview quality profiles.
- Updated default encoding settings to HEVC 10-bit, VBR 18, P6, spatial AQ and lookahead.
- Expanded color metadata preservation and updated automatic recommendations.

## [2.5.0]

- Added scene detection and per-scene quality settings for full exports.
- Added deinterlacing, noise reduction and debanding controls.
- Added SSIM/PSNR measurement and synchronized, zoomable comparison playback.

## [2.4.0]

- Added the GPU dashboard, automatic settings recommendations and output size estimates.
- Added export history, preset import/export and VSR benchmarking.

## [2.3.0]

- Added fullscreen comparison with side-by-side and wipe views, zoom, pan and frame stepping.

## [2.2.0]

- Added aspect-ratio controls, MKV/MP4 output selection and VBR quality controls.
- Expanded advanced encoding, audio, subtitle and chapter settings.

## [2.1.0]

- Added the Rust desktop edition with Tauri, React and Material UI.
- Added persistent interface themes and an About panel.

## [1.0.4]

- Fixed BCJ2 archive extraction by bundling 7-Zip in the Python edition.

## [1.0.2]

- Added the official NVEncC download option to Tool settings.
- Updated the per-user Windows installer and portable build.

## [1.0.1]

- Added a per-user Windows installer and portable executable.

## [python-portable]

- Initial portable Python desktop build with local queue and export controls.
