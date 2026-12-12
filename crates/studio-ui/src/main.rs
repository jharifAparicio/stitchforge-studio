//! StitchForge Studio desktop application entrypoint.

mod app;
mod camera;
mod canvas_grid;
mod digitizing;
mod hoops;
mod panels;
mod renderer;
mod reshape;
mod worker;

use iced::Theme;

use crate::app::StudioApp;

fn main() -> iced::Result {
    iced::application(StudioApp::boot, StudioApp::update, StudioApp::view)
        .title(StudioApp::title)
        .subscription(StudioApp::subscription)
        .theme(Theme::Dark)
        .window_size((1280.0, 820.0))
        .run()
}
