#![windows_subsystem = "windows"]

mod config;
mod index;
mod search;
mod ui;
mod watcher;

fn main() {
    ui::run_app();
}
