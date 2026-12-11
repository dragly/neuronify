pub mod app;
pub mod audio;
pub mod camera;
pub mod components;
pub mod constants;
pub mod dendrites;
pub mod editor;
pub mod elements;
pub mod examples;
pub mod feedback;
pub mod fire_hint;
pub mod frame_clock;
pub mod gui;
pub mod inertia;
pub mod input;
pub mod landing;
pub mod legacy;
pub mod library;
pub mod links;
pub mod measurement;
pub mod note;
pub mod rendering;
pub mod report;
pub mod serialization;
pub mod settings;
pub mod simulation;
pub mod stimuli;
pub mod third_party;
pub mod tips;
pub mod tools;

mod app_icon;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
mod window;

pub use app::Neuronify;
pub use components::*;
pub use constants::*;
pub use simulation::{run_headless, Engine, Spike};
pub use tools::*;

pub fn run(version: &'static str, build: landing::about::Build) {
    // On the web, a page can name a file with `?file=<url>`.
    // Neuronify then shows it the way it would look embedded on a web page,
    // with the editor hidden until the reader presses Edit.
    #[cfg(target_arch = "wasm32")]
    let embedded = web::fetch_requested_file();
    #[cfg(not(target_arch = "wasm32"))]
    let embedded = false;
    visula::run(move |application| {
        let mut neuronify = Neuronify::new(application, version, build);
        if embedded {
            neuronify.landing = None;
        }
        neuronify
    });
}
