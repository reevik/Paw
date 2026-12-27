#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    paw_lib::run(&paw_lib::edition::OpenSource, tauri::generate_context!());
}
