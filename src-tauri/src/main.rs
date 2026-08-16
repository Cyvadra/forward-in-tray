#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    forward_in_tray_lib::run();
}
