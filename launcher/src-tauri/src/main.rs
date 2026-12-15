#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() == 3 && args[1] == "--video-picker" {
        if let Some(mode @ ("single" | "multiple")) = args[2].to_str() {
            navigator_server::video_picker(mode);
            return;
        }
    }
    course_navigator_launcher_lib::run();
}
