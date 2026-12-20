use egui::Response;

#[cfg(not(target_arch = "wasm32"))]
pub fn toggle_on_click(_response: &Response) {}

#[cfg(target_arch = "wasm32")]
pub fn toggle_on_click(response: &Response) {
    crate::web::toggle_full_screen_on_pointer_up(response);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn is_on() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
pub fn is_on() -> bool {
    crate::web::is_full_screen()
}
