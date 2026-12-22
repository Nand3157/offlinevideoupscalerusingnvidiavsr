#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod backend;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(backend::Runtime::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                backend::on_close(window.app_handle(), api);
            }
        })
        .invoke_handler(tauri::generate_handler![
            backend::load_tools, backend::save_tools, backend::check_tools,
            backend::probe_video, backend::build_command, backend::start_encode,
            backend::cancel_encode, backend::compare_frames, backend::compare_info, backend::scan_folder,
            backend::latest_release, backend::download_nvencc, backend::cancel_download
            , backend::gpu_stats, backend::recommend_settings, backend::load_presets,
            backend::save_preset, backend::delete_preset, backend::import_preset, backend::export_preset,
            backend::load_history, backend::clear_history, backend::run_benchmark, backend::cancel_benchmark,
            backend::detect_scenes, backend::quality_metrics, backend::comparison_playback,
            backend::is_tool_setup, backend::finish_tool_setup, backend::download_ffmpeg,
            backend::merge_exports, backend::cancel_merge
        ])
        .run(tauri::generate_context!())
        .expect("failed to run VSR Studio");
}
