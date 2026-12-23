use egui::Response;

pub const SUPPORT: &str = "https://dragly.org/neuronify/support";
pub const APP: &str = "https://dragly.org/neuronify/app/";

#[cfg(not(target_arch = "wasm32"))]
pub fn open_on_click(response: &Response, url: &str) {
    if response.clicked() {
        response.ctx.open_url(egui::OpenUrl::new_tab(url));
    }
}

#[cfg(target_arch = "wasm32")]
pub fn open_on_click(response: &Response, url: &str) {
    crate::web::open_on_pointer_up(response, url);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn app() -> String {
    APP.to_owned()
}

#[cfg(target_arch = "wasm32")]
pub fn app() -> String {
    crate::web::app_address().unwrap_or_else(|| APP.to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> =
        const { std::cell::RefCell::new(None) };
    static COPY_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(not(target_arch = "wasm32"))]
fn copy(text: &str) -> Result<(), arboard::Error> {
    CLIPBOARD.with_borrow_mut(|clipboard| {
        let mut opened = match clipboard.take() {
            Some(opened) => opened,
            None => arboard::Clipboard::new()?,
        };
        let copied = opened.set_text(text);
        *clipboard = Some(opened);
        copied
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn copy_on_click(response: &Response, text: &str) {
    if response.clicked() {
        if let Err(error) = copy(text) {
            log::error!("Could not copy: {error}");
            COPY_FAILED.set(true);
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub fn copy_on_click(response: &Response, text: &str) {
    crate::web::copy_on_pointer_up(response, text);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn take_copy_failure() -> bool {
    COPY_FAILED.replace(false)
}

#[cfg(target_arch = "wasm32")]
pub fn take_copy_failure() -> bool {
    crate::web::take_copy_failure()
}
