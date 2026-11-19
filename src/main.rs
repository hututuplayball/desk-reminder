#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod activation;
mod app;
mod autostart;
mod icon;
mod model;
mod platform;
mod schedule;
mod store;

slint::include_modules!();

fn main() {
    let instance = match single_instance::SingleInstance::new("dev.deskreminder.app") {
        Ok(instance) => instance,
        Err(_) => return,
    };
    if !instance.is_single() {
        activation::notify_existing();
        return;
    }

    if let Err(error) = app::run() {
        eprintln!("desk-reminder error: {error}");
    }
}
