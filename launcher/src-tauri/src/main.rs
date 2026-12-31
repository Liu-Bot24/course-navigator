#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    // Stdio processes must never open a window or activate the single-instance
    // desktop application, including on bad arguments or a revoked profile.
    if let Some(status) = course_navigator_launcher_lib::agent::command(&args) {
        std::process::exit(status);
    }
    if args.len() == 3 && args[1] == "--video-picker" {
        if let Some(mode @ ("single" | "multiple")) = args[2].to_str() {
            navigator_server::video_picker(mode);
            return;
        }
    }
    course_navigator_launcher_lib::run();
}
