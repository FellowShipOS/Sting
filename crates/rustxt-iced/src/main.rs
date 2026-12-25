#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod context_area;
mod dictation;
mod document;
mod download;
mod fellowship;
mod fonts;
mod icons;
mod instance;
mod language;
mod markdown;
mod platform;
mod search;
mod speech;
mod style;
mod tab_strip;
mod voices;

fn main() -> iced::Result {
    app::run()
}
