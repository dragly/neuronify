#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use neuronify_core::landing::about::Build;

fn main() {
    let build = match option_env!("NEURONIFY_COMMIT") {
        Some(commit) => Build::Development { commit },
        None => Build::Release,
    };
    neuronify_core::run(env!("CARGO_PKG_VERSION"), build);
}
