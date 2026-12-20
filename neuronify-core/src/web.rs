//! Files in the browser: loading one named in the page URL, as in
//! `index.html?file=examples/tutorial/2_leaks.neuronify`, loading one the user picks,
//! and downloading or sharing a save.
//! Also hides the loading screen of `index.html` or of an embed once there is something to show,
//! and types into egui text fields from a hidden text area so phones show their keyboard,
//! measuring how much of the page the keyboard covers.
//!
//! Fetching and reading are asynchronous and visula's event loop never returns on the web,
//! so the result is left here for `Neuronify::update` to pick up.

use std::cell::{Cell, RefCell};

use egui::text::{CCursor, CCursorRange};
use egui::text_edit::{TextEditOutput, TextEditState};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AddEventListenerOptions, Document, DomException, File, FilePropertyBag, HtmlAnchorElement,
    HtmlElement, HtmlInputElement, HtmlTextAreaElement, Response, ShareData, Url,
};

use crate::app::{Scrolling, Start};
use crate::library::UNTITLED;

const REVOKE_DELAY_MS: i32 = 10_000;
const TICK_MS: u32 = 10;
const THUMP_MS: u32 = 35;
const SNAP_GAP_MS: u32 = 60;
const SHARED_TYPE: &str = "application/octet-stream";
const EMBEDDED_KEYBOARD: f32 = 0.5;
const STARTING_CANVAS: &str = "canvas[data-neuronify-state=starting]";
const EMBEDDED_FILE: &str = "data-neuronify";
const EMBED_STATE: &str = "data-neuronify-state";
const LOADING_EMBED: &str = "loading";
const RUNNING_EMBED: &str = "running";
const APP_ADDRESS: &str = "data-neuronify-app";
const SCENE_IN_ADDRESS: &str = "#scene=";
const FILLED_WINDOW_STYLE: &str = "position: fixed; inset: 0; width: 100%; height: 100%; \
    margin: 0; border: 0; border-radius: 0; z-index: 2147483647;";
const KEYBOARD_STYLE: &str = "left: 0; top: 0; opacity: 0; \
    pointer-events: none; border: 0; padding: 0; margin: 0; resize: none; overflow: hidden; \
    font-size: 16px;";

#[derive(Clone, PartialEq)]
enum Release {
    Open(String),
    Copy(String),
    FullScreen,
    OpenScene,
}

impl Release {
    fn act(&self) {
        match self {
            Release::Open(url) => open_in_new_tab(url),
            Release::Copy(text) => copy(text),
            Release::FullScreen => toggle_full_screen(),
            Release::OpenScene => open_offered_scene(),
        }
    }
}

struct Filling {
    style: String,
    scroll: (f64, f64),
}

struct Pressed {
    release: Release,
    context: egui::Context,
    pass: u64,
}

struct TouchedField {
    id: egui::Id,
    multiline: bool,
    context: egui::Context,
    pass: u64,
}

struct Keyboard {
    area: HtmlTextAreaElement,
    field: Option<egui::Id>,
    typed: Option<Typed>,
    size: egui::Vec2,
    canvas: Option<(HtmlElement, String)>,
}

#[derive(PartialEq)]
struct Typed {
    value: String,
    selection: (u32, u32),
}

pub struct LoadedFile {
    pub name: String,
    pub bytes: Vec<u8>,
    pub source: Source,
}

pub enum Source {
    Picked,
    Fetched { url: Option<String> },
    Address,
}

pub enum ReadError {
    Fetch { url: String, reason: String },
    Read { name: String, reason: String },
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            ReadError::Fetch { url, reason } => {
                write!(formatter, "Could not fetch {url}: {reason}")
            }
            ReadError::Read { name, reason } => {
                write!(formatter, "Could not read {name}: {reason}")
            }
        }
    }
}

pub fn reason(error: &JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map(|error| String::from(error.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

thread_local! {
    static LOADED: RefCell<Option<Result<LoadedFile, ReadError>>> = const { RefCell::new(None) };
    static FETCHING: Cell<bool> = const { Cell::new(false) };
    static MISSING_LINK: Cell<bool> = const { Cell::new(false) };
    static LOADING_SCREEN_SHOWN: Cell<bool> = const { Cell::new(true) };
    static PRESSED: RefCell<Option<Pressed>> = const { RefCell::new(None) };
    static DONE_ON_POINTER_UP: RefCell<Option<Release>> = const { RefCell::new(None) };
    static LISTENING_FOR_RELEASE: Cell<bool> = const { Cell::new(false) };
    static COPY_FAILED: Cell<bool> = const { Cell::new(false) };
    static TOUCHED_FIELD: RefCell<Option<TouchedField>> = const { RefCell::new(None) };
    static LISTENING_FOR_FIELD_RELEASE: Cell<bool> = const { Cell::new(false) };
    static KEYBOARD: RefCell<Option<Keyboard>> = const { RefCell::new(None) };
    static COVERED_BY_KEYBOARD: Cell<f32> = const { Cell::new(0.0) };
    static SHARING: Cell<bool> = const { Cell::new(false) };
    static SHARE_FAILURE: RefCell<Option<JsValue>> = const { RefCell::new(None) };
    static EMBEDDED_CANVAS: RefCell<Option<HtmlElement>> = const { RefCell::new(None) };
    static FILLING: RefCell<Option<Filling>> = const { RefCell::new(None) };
    static OFFERED_SCENE: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn start() -> Start {
    if let Some(canvas) = starting_canvas() {
        if canvas.id().is_empty() {
            canvas.set_id(&format!("neuronify-{:08x}", rand::random::<u32>()));
        }
        let start = Start::Embed {
            canvas: canvas.id(),
        };
        if let Some(url) = canvas.get_attribute(EMBEDDED_FILE) {
            fetch_file(url);
        }
        set_embed_state(&canvas, LOADING_EMBED);
        EMBEDDED_CANVAS.set(Some(canvas));
        return start;
    }
    if let Some(scene) = take_scene_in_address() {
        LOADED.set(Some(scene));
        return Start::File;
    }
    match requested_file() {
        Some(url) => {
            fetch_file(url);
            Start::File
        }
        None => Start::Landing,
    }
}

fn starting_canvas() -> Option<HtmlElement> {
    document()
        .ok()?
        .query_selector(STARTING_CANVAS)
        .ok()
        .flatten()?
        .dyn_into()
        .ok()
}

fn fetch_file(url: String) {
    FETCHING.set(true);
    wasm_bindgen_futures::spawn_local(async move {
        let result = fetch_bytes(&url)
            .await
            .map(|bytes| LoadedFile {
                name: name_in(&url),
                bytes,
                source: Source::Fetched {
                    url: absolute(&url),
                },
            })
            .map_err(|error| ReadError::Fetch {
                url: url.clone(),
                reason: reason(&error),
            });
        LOADED.with(|loaded| *loaded.borrow_mut() = Some(result));
        FETCHING.set(false);
    });
}

/// Returns a fetched or picked file once, after it has been read.
pub fn take_loaded_file() -> Option<Result<LoadedFile, ReadError>> {
    LOADED.with(|loaded| loaded.borrow_mut().take())
}

pub fn fetch_beside(origin: &str, name: &str) -> bool {
    let Some(url) = Url::new_with_base(name, origin).ok().map(|url| url.href()) else {
        return false;
    };
    wasm_bindgen_futures::spawn_local(async move {
        match fetch_bytes(&url).await {
            Ok(bytes) => {
                let file = LoadedFile {
                    name: name_in(&url),
                    bytes,
                    source: Source::Fetched { url: Some(url) },
                };
                LOADED.with(|loaded| *loaded.borrow_mut() = Some(Ok(file)));
            }
            Err(error) => {
                log::warn!("Could not fetch {url}: {error:?}");
                MISSING_LINK.set(true);
            }
        }
    });
    true
}

pub fn take_missing_link() -> bool {
    MISSING_LINK.replace(false)
}

fn absolute(url: &str) -> Option<String> {
    let page = web_sys::window()?.location().href().ok()?;
    Url::new_with_base(url, &page).ok().map(|url| url.href())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadingScreen {
    Shown,
    Hidden,
}

pub fn hide_loading_screen_when_ready() -> LoadingScreen {
    if FETCHING.get() {
        return LoadingScreen::Shown;
    }
    if !LOADING_SCREEN_SHOWN.replace(false) {
        return LoadingScreen::Hidden;
    }
    if let Some(canvas) = embedded_canvas() {
        set_embed_state(&canvas, RUNNING_EMBED);
    } else if let Some(screen) = document()
        .ok()
        .and_then(|document| document.get_element_by_id("loading"))
    {
        screen.set_class_name("done");
    }
    LoadingScreen::Hidden
}

fn set_embed_state(canvas: &HtmlElement, state: &str) {
    if let Err(error) = canvas.set_attribute(EMBED_STATE, state) {
        log::warn!("Could not mark the embed {state}: {}", reason(&error));
    }
}

pub fn pick_file() -> Result<(), JsValue> {
    let document = document()?;
    let input: HtmlInputElement = document.create_element("input")?.dyn_into()?;
    input.set_type("file");
    input.set_hidden(true);
    let picked = input.clone();
    let on_change = Closure::once_into_js(move || {
        picked.remove();
        let Some(file) = picked.files().and_then(|files| files.get(0)) else {
            return;
        };
        wasm_bindgen_futures::spawn_local(async move {
            let result = JsFuture::from(file.array_buffer())
                .await
                .map(|buffer| LoadedFile {
                    name: stem(&file.name()).to_owned(),
                    bytes: js_sys::Uint8Array::new(&buffer).to_vec(),
                    source: Source::Picked,
                })
                .map_err(|error| ReadError::Read {
                    name: file.name(),
                    reason: reason(&error),
                });
            LOADED.with(|loaded| *loaded.borrow_mut() = Some(result));
        });
    });
    input.set_onchange(Some(on_change.unchecked_ref()));
    document.body().ok_or("no body")?.append_child(&input)?;
    input.click();
    Ok(())
}

pub fn download(bytes: &[u8], name: &str) -> Result<(), JsValue> {
    let document = document()?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let url =
        Url::create_object_url_with_blob(&web_sys::Blob::new_with_u8_array_sequence(&parts)?)?;
    let link: HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    link.set_href(&url);
    link.set_download(name);
    click(&document, &link)?;
    let revoke = Closure::once_into_js(move || Url::revoke_object_url(&url));
    web_sys::window()
        .ok_or("no global window")?
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            revoke.unchecked_ref(),
            REVOKE_DELAY_MS,
        )?;
    Ok(())
}

pub fn can_share(name: &str) -> bool {
    let Some(navigator) = web_sys::window().map(|window| window.navigator()) else {
        return false;
    };
    js_sys::Reflect::has(&navigator, &"canShare".into()).unwrap_or(false)
        && file(&[], name).is_ok_and(|file| navigator.can_share_with_data(&share_data(&file)))
}

pub fn is_ios() -> bool {
    let Some(navigator) = web_sys::window().map(|window| window.navigator()) else {
        return false;
    };
    let agent = navigator.user_agent().unwrap_or_default();
    let ipad_posing_as_mac = agent.contains("Macintosh") && navigator.max_touch_points() > 1;
    ["iPhone", "iPad", "iPod"]
        .iter()
        .any(|device| agent.contains(device))
        || ipad_posing_as_mac
}

pub fn share(bytes: &[u8], name: &str) -> Result<(), JsValue> {
    let navigator = web_sys::window().ok_or("no global window")?.navigator();
    let shared = navigator.share_with_data(&share_data(&file(bytes, name)?));
    SHARING.set(true);
    wasm_bindgen_futures::spawn_local(async move {
        let result = JsFuture::from(shared).await;
        SHARING.set(false);
        if let Err(error) = result {
            let cancelled = error
                .dyn_ref::<DomException>()
                .is_some_and(|error| error.name() == "AbortError");
            if !cancelled {
                log::error!("Could not share: {error:?}");
                SHARE_FAILURE.with(|failure| *failure.borrow_mut() = Some(error));
            }
        }
    });
    Ok(())
}

pub fn sharing() -> bool {
    SHARING.get()
}

pub fn take_share_failure() -> Option<JsValue> {
    SHARE_FAILURE.with(|failure| failure.borrow_mut().take())
}

pub fn open_on_pointer_up(response: &egui::Response, url: &str) {
    act_on_pointer_up(response, Release::Open(url.to_owned()));
}

pub fn copy_on_pointer_up(response: &egui::Response, text: &str) {
    act_on_pointer_up(response, Release::Copy(text.to_owned()));
}

pub fn take_copy_failure() -> bool {
    COPY_FAILED.replace(false)
}

pub fn toggle_full_screen_on_pointer_up(response: &egui::Response) {
    act_on_pointer_up(response, Release::FullScreen);
}

pub fn is_full_screen() -> bool {
    let Some(canvas) = embedded_canvas() else {
        return false;
    };
    let shown = document()
        .ok()
        .and_then(|document| document.fullscreen_element());
    shown.is_some_and(|shown| *canvas == shown) || fills_window()
}

pub fn set_scrolling(window: &visula::winit::window::Window, scrolling: Scrolling) {
    use visula::winit::platform::web::WindowExtWebSys;
    let (prevent_default, touches) = match scrolling {
        Scrolling::Scene => (true, "none"),
        Scrolling::Page => (false, "manipulation"),
    };
    window.set_prevent_default(prevent_default);
    let Some(canvas) = window.canvas() else {
        return;
    };
    if let Err(error) = canvas.style().set_property("touch-action", touches) {
        log::error!("Could not set which touches the canvas takes: {error:?}");
    }
}

pub fn offer_scene(bytes: &[u8]) {
    let offered = scene_link(bytes);
    if let Err(error) = &offered {
        log::error!("Could not offer the scene: {error:?}");
    }
    OFFERED_SCENE.set(offered.ok());
}

pub fn open_scene_on_pointer_up(response: &egui::Response) {
    act_on_pointer_up(response, Release::OpenScene);
}

fn scene_link(bytes: &[u8]) -> Result<String, JsValue> {
    let app = embedded_canvas()
        .and_then(|canvas| canvas.get_attribute(APP_ADDRESS))
        .ok_or("no address of the app on the canvas")?;
    let window = web_sys::window().ok_or("no global window")?;
    let binary: String = bytes.iter().copied().map(char::from).collect();
    Ok(format!("{app}{SCENE_IN_ADDRESS}{}", window.btoa(&binary)?))
}

fn open_offered_scene() {
    match OFFERED_SCENE.with_borrow(Clone::clone) {
        Some(url) => open_in_new_tab(&url),
        None => log::error!("Could not open the scene: none was offered"),
    }
}

fn take_scene_in_address() -> Option<Result<LoadedFile, ReadError>> {
    let window = web_sys::window()?;
    let location = window.location();
    let hash = location.hash().ok()?;
    let encoded = hash.strip_prefix(SCENE_IN_ADDRESS)?;
    let scene = scene_bytes(&window, encoded)
        .map(|bytes| LoadedFile {
            name: UNTITLED.to_owned(),
            bytes,
            source: Source::Address,
        })
        .map_err(|error| ReadError::Read {
            name: UNTITLED.to_owned(),
            reason: reason(&error),
        });
    let address = format!(
        "{}{}",
        location.pathname().unwrap_or_default(),
        location.search().unwrap_or_default()
    );
    let cleared = window
        .history()
        .and_then(|history| history.replace_state_with_url(&JsValue::NULL, "", Some(&address)));
    if let Err(error) = cleared {
        log::error!("Could not take the scene out of the address: {error:?}");
    }
    Some(scene)
}

fn scene_bytes(window: &web_sys::Window, encoded: &str) -> Result<Vec<u8>, JsValue> {
    window
        .atob(encoded)?
        .chars()
        .map(|byte| u8::try_from(u32::from(byte)).map_err(|_| "a character beyond one byte".into()))
        .collect()
}

fn fills_window() -> bool {
    FILLING.with_borrow(Option::is_some)
}

fn toggle_full_screen() {
    let Some(canvas) = embedded_canvas() else {
        return;
    };
    let switched = match is_full_screen() {
        true => leave_full_screen(&canvas),
        false => enter_full_screen(&canvas),
    };
    if let Err(error) = switched {
        log::error!("Could not switch full screen: {error:?}");
    }
}

fn enter_full_screen(canvas: &HtmlElement) -> Result<(), JsValue> {
    let enabled = js_sys::Reflect::get(&document()?.into(), &"fullscreenEnabled".into())?;
    if enabled.as_bool() == Some(true) {
        return canvas.request_fullscreen();
    }
    let window = web_sys::window().ok_or("no global window")?;
    let style = canvas.get_attribute("style").unwrap_or_default();
    let scroll = (window.scroll_x()?, window.scroll_y()?);
    canvas.set_attribute("style", &format!("{style}; {FILLED_WINDOW_STYLE}"))?;
    FILLING.set(Some(Filling { style, scroll }));
    Ok(())
}

fn leave_full_screen(canvas: &HtmlElement) -> Result<(), JsValue> {
    let Some(filling) = FILLING.take() else {
        document()?.exit_fullscreen();
        return Ok(());
    };
    canvas.set_attribute("style", &filling.style)?;
    let (x, y) = filling.scroll;
    web_sys::window()
        .ok_or("no global window")?
        .scroll_to_with_x_and_y(x, y);
    Ok(())
}

fn act_on_pointer_up(response: &egui::Response, release: Release) {
    if response.is_pointer_button_down_on() && response.contains_pointer() {
        PRESSED.with(|pressed| {
            *pressed.borrow_mut() = Some(Pressed {
                release: release.clone(),
                context: response.ctx.clone(),
                pass: response.ctx.cumulative_pass_nr(),
            })
        });
        listen_for_release();
    }
    if response.clicked() {
        let done = DONE_ON_POINTER_UP.with(|done| done.borrow_mut().take());
        if done.as_ref() != Some(&release) {
            release.act();
        }
    }
}

fn listen_for_release() {
    if LISTENING_FOR_RELEASE.with(|listening| listening.replace(true)) {
        return;
    }
    let listening = once_on_pointer_up(|| {
        LISTENING_FOR_RELEASE.with(|listening| listening.set(false));
        let pressed = PRESSED.with(|pressed| pressed.borrow_mut().take());
        let released =
            pressed.filter(|pressed| pressed.context.cumulative_pass_nr() == pressed.pass + 1);
        if let Some(pressed) = &released {
            pressed.release.act();
        }
        DONE_ON_POINTER_UP
            .with(|done| *done.borrow_mut() = released.map(|pressed| pressed.release));
    });
    if let Err(error) = listening {
        LISTENING_FOR_RELEASE.with(|listening| listening.set(false));
        log::error!("Could not listen for the release: {error:?}");
    }
}

fn copy(text: &str) {
    let clipboard = web_sys::window().map(|window| window.navigator().clipboard());
    let Some(clipboard) = clipboard.filter(|clipboard| !clipboard.is_undefined()) else {
        log::error!("Could not copy: the browser has no clipboard here");
        COPY_FAILED.set(true);
        return;
    };
    let written = JsFuture::from(clipboard.write_text(text));
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = written.await {
            log::error!("Could not copy: {error:?}");
            COPY_FAILED.set(true);
        }
    });
}

fn once_on_pointer_up(on_pointer_up: impl FnOnce() + 'static) -> Result<(), JsValue> {
    let on_pointer_up = Closure::once_into_js(on_pointer_up);
    let once = AddEventListenerOptions::new();
    once.set_once(true);
    web_sys::window()
        .ok_or("no global window")?
        .add_event_listener_with_callback_and_add_event_listener_options(
            "pointerup",
            on_pointer_up.unchecked_ref(),
            &once,
        )
}

pub fn take_typed(
    context: &egui::Context,
    id: egui::Id,
    text: &mut String,
    multiline: bool,
) -> bool {
    KEYBOARD.with_borrow_mut(|keyboard| {
        let Some(keyboard) = keyboard.as_mut().filter(|keyboard| keyboard.types_into(id)) else {
            return false;
        };
        let Some(last) = &keyboard.typed else {
            return false;
        };
        let now = keyboard.read();
        if now == *last {
            if *text != last.value {
                keyboard.typed = None;
            }
            return false;
        }
        let finished = !multiline && now.value.contains('\n');
        let value = match finished {
            true => now.value.replace('\n', ""),
            false => now.value.clone(),
        };
        let changed = *text != value;
        *text = value;
        if finished {
            context.memory_mut(|memory| memory.surrender_focus(id));
            keyboard.release();
            return changed;
        }
        let (start, end) = now.selection;
        let mut state = TextEditState::load(context, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(chars_in(text, start)),
            CCursor::new(chars_in(text, end)),
        )));
        state.store(context, id);
        keyboard.typed = Some(now);
        changed
    })
}

pub fn type_on_pointer_up(response: &egui::Response, field: egui::Id, multiline: bool) {
    if response.is_pointer_button_down_on()
        && response.contains_pointer()
        && response.ctx.input(|input| input.any_touches())
    {
        touch_field(&response.ctx, field, multiline);
    }
}

pub fn follow_text_field(ui: &egui::Ui, output: &TextEditOutput, text: &str, multiline: bool) {
    let response = &output.response;
    let context = ui.ctx();
    if response.is_pointer_button_down_on() && context.input(|input| input.any_touches()) {
        touch_field(context, response.id, multiline);
    }
    let Some(range) = output.cursor_range.filter(|_| response.has_focus()) else {
        return;
    };
    let typing = KEYBOARD.with_borrow_mut(|keyboard| {
        let Some(keyboard) = keyboard
            .as_mut()
            .filter(|keyboard| keyboard.types_into(response.id))
        else {
            return false;
        };
        keyboard.fit(response.rect.size() * context.zoom_factor());
        let [start, end] = range
            .sorted_cursors()
            .map(|cursor| utf16_length(text, cursor.index));
        match &keyboard.typed {
            Some(typed) if typed.value == text && typed.selection == (start, end) => {}
            Some(typed) if typed.value == text => keyboard.select(start, end),
            _ => keyboard.write(text, start, end),
        }
        true
    });
    if typing {
        let cursor = output
            .galley
            .pos_from_cursor(range.primary)
            .translate(output.galley_pos.to_vec2());
        ui.scroll_to_rect(cursor.expand2(egui::vec2(0.0, cursor.height())), None);
    }
}

pub fn settle_keyboard(context: &egui::Context) {
    let covered = KEYBOARD.with_borrow_mut(|keyboard| {
        let Some(keyboard) = keyboard.as_mut() else {
            return 0.0;
        };
        if !keyboard.focused() {
            keyboard.let_canvas_focus();
            return 0.0;
        }
        if context.memory(|memory| memory.focused()) != keyboard.field {
            keyboard.release();
            return 0.0;
        }
        context.input_mut(|input| input.focused = true);
        hidden_by_keyboard(context)
    });
    COVERED_BY_KEYBOARD.set(covered);
}

pub fn covered_by_keyboard() -> f32 {
    COVERED_BY_KEYBOARD.get()
}

fn hidden_by_keyboard(context: &egui::Context) -> f32 {
    let Some(window) = web_sys::window() else {
        return 0.0;
    };
    let below = below_visual_viewport(&window) / context.zoom_factor();
    let embedded = window.top().ok().flatten().is_some_and(|top| top != window);
    if embedded && below <= 0.0 {
        context.content_rect().height() * EMBEDDED_KEYBOARD
    } else {
        below
    }
}

fn below_visual_viewport(window: &web_sys::Window) -> f32 {
    let page = embedded_canvas().map(web_sys::Element::from).or_else(|| {
        window
            .document()
            .and_then(|document| document.document_element())
    });
    let (Some(viewport), Some(page)) = (window.visual_viewport(), page) else {
        return 0.0;
    };
    let shown = viewport.offset_top() + viewport.height();
    (page.get_bounding_client_rect().bottom() - shown).max(0.0) as f32
}

fn touch_field(context: &egui::Context, id: egui::Id, multiline: bool) {
    TOUCHED_FIELD.set(Some(TouchedField {
        id,
        multiline,
        context: context.clone(),
        pass: context.cumulative_pass_nr(),
    }));
    listen_for_field_release();
}

fn listen_for_field_release() {
    if LISTENING_FOR_FIELD_RELEASE.replace(true) {
        return;
    }
    let listening = once_on_pointer_up(|| {
        LISTENING_FOR_FIELD_RELEASE.set(false);
        let touched = TOUCHED_FIELD
            .take()
            .filter(|field| field.context.cumulative_pass_nr() == field.pass + 1);
        if let Some(field) = touched {
            show_keyboard(&field);
        }
    });
    if let Err(error) = listening {
        LISTENING_FOR_FIELD_RELEASE.set(false);
        log::error!("Could not listen for the text field's release: {error:?}");
    }
}

fn show_keyboard(field: &TouchedField) {
    KEYBOARD.with_borrow_mut(|keyboard| {
        if keyboard.is_none() {
            *keyboard = Keyboard::attach()
                .inspect_err(|error| log::error!("Could not add a text area: {error:?}"))
                .ok();
        }
        let Some(keyboard) = keyboard else {
            return;
        };
        if let Err(error) = keyboard.focus(field) {
            log::error!("Could not show the keyboard: {error:?}");
        }
        field
            .context
            .memory_mut(|memory| memory.request_focus(field.id));
    });
}

impl Keyboard {
    fn attach() -> Result<Self, JsValue> {
        let document = document()?;
        let area: HtmlTextAreaElement = document.create_element("textarea")?.dyn_into()?;
        area.set_attribute("style", &keyboard_style())?;
        document.body().ok_or("no body")?.append_child(&area)?;
        Ok(Self {
            area,
            field: None,
            typed: None,
            size: egui::Vec2::ZERO,
            canvas: None,
        })
    }

    fn focus(&mut self, field: &TouchedField) -> Result<(), JsValue> {
        let enter = if field.multiline { "enter" } else { "done" };
        self.area.set_attribute("enterkeyhint", enter)?;
        self.area.set_value("");
        self.field = Some(field.id);
        self.typed = None;
        self.keep_canvas_unfocused();
        self.area.focus()
    }

    fn keep_canvas_unfocused(&mut self) {
        if self.canvas.is_some() {
            return;
        }
        let active = document()
            .ok()
            .and_then(|document| document.active_element())
            .and_then(|element| element.dyn_into::<HtmlElement>().ok());
        let Some(canvas) = active.filter(|element| element.tag_name() == "CANVAS") else {
            return;
        };
        let Some(tabindex) = canvas.get_attribute("tabindex") else {
            return;
        };
        match canvas.remove_attribute("tabindex") {
            Ok(()) => self.canvas = Some((canvas, tabindex)),
            Err(error) => log::error!("Could not keep the canvas from taking focus: {error:?}"),
        }
    }

    fn let_canvas_focus(&mut self) -> Option<HtmlElement> {
        let (canvas, tabindex) = self.canvas.take()?;
        if let Err(error) = canvas.set_attribute("tabindex", &tabindex) {
            log::error!("Could not let the canvas take focus again: {error:?}");
        }
        Some(canvas)
    }

    fn fit(&mut self, size: egui::Vec2) {
        if size == self.size {
            return;
        }
        let style = format!(
            "{} width: {}px; height: {}px;",
            keyboard_style(),
            size.x,
            size.y
        );
        match self.area.set_attribute("style", &style) {
            Ok(()) => self.size = size,
            Err(error) => log::error!("Could not size the text area: {error:?}"),
        }
    }

    fn focused(&self) -> bool {
        let area: &web_sys::Element = self.area.as_ref();
        document()
            .ok()
            .and_then(|document| document.active_element())
            .is_some_and(|active| active == *area)
    }

    fn types_into(&self, id: egui::Id) -> bool {
        self.field == Some(id) && self.focused()
    }

    fn read(&self) -> Typed {
        let start = self.area.selection_start().ok().flatten().unwrap_or(0);
        let end = self.area.selection_end().ok().flatten().unwrap_or(start);
        Typed {
            value: self.area.value(),
            selection: (start, end),
        }
    }

    fn write(&mut self, text: &str, start: u32, end: u32) {
        self.area.set_value(text);
        self.select(start, end);
    }

    fn select(&mut self, start: u32, end: u32) {
        if let Err(error) = self.area.set_selection_range(start, end) {
            log::error!("Could not move the text area's cursor: {error:?}");
        }
        self.typed = Some(self.read());
    }

    fn release(&mut self) {
        self.field = None;
        self.typed = None;
        if let Err(error) = self.area.blur() {
            log::error!("Could not hide the keyboard: {error:?}");
        }
        if let Some(canvas) = self.let_canvas_focus() {
            if let Err(error) = canvas.focus() {
                log::error!("Could not focus the canvas: {error:?}");
            }
        }
    }
}

fn embedded_canvas() -> Option<HtmlElement> {
    EMBEDDED_CANVAS.with_borrow(Clone::clone)
}

fn keyboard_style() -> String {
    let position = match embedded_canvas() {
        Some(_) => "fixed",
        None => "absolute",
    };
    format!("position: {position}; {KEYBOARD_STYLE}")
}

fn chars_in(text: &str, utf16_units: u32) -> usize {
    let mut units = 0;
    text.chars()
        .take_while(|character| {
            units += character.len_utf16() as u32;
            units <= utf16_units
        })
        .count()
}

fn utf16_length(text: &str, chars: usize) -> u32 {
    text.chars()
        .take(chars)
        .map(|character| character.len_utf16() as u32)
        .sum()
}

fn open_in_new_tab(url: &str) {
    if let Err(error) = click_link_to_new_tab(url) {
        log::error!("Could not open {url}: {error:?}");
    }
}

fn click_link_to_new_tab(url: &str) -> Result<(), JsValue> {
    let document = document()?;
    let link: HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    link.set_href(url);
    link.set_target("_blank");
    click(&document, &link)
}

fn click(document: &Document, link: &HtmlAnchorElement) -> Result<(), JsValue> {
    document.body().ok_or("no body")?.append_child(link)?;
    link.click();
    link.remove();
    Ok(())
}

pub fn tick() {
    buzz(TICK_MS);
}

pub fn thump() {
    buzz(THUMP_MS);
}

pub fn snap() {
    let pattern = js_sys::Array::of3(&TICK_MS.into(), &SNAP_GAP_MS.into(), &TICK_MS.into());
    vibrate(|navigator| navigator.vibrate_with_pattern(&pattern));
}

fn buzz(duration: u32) {
    vibrate(|navigator| navigator.vibrate_with_duration(duration));
}

fn vibrate(pattern: impl FnOnce(&web_sys::Navigator) -> bool) {
    let Some(navigator) = web_sys::window().map(|window| window.navigator()) else {
        return;
    };
    if js_sys::Reflect::has(&navigator, &"vibrate".into()).unwrap_or(false) {
        pattern(&navigator);
    } else if is_ios() {
        if let Err(error) = flip_hidden_switch() {
            log::error!("Could not tick: {error:?}");
        }
    }
}

fn flip_hidden_switch() -> Result<(), JsValue> {
    let document = document()?;
    let label: HtmlElement = document.create_element("label")?.dyn_into()?;
    let switch: HtmlInputElement = document.create_element("input")?.dyn_into()?;
    switch.set_type("checkbox");
    switch.set_attribute("switch", "")?;
    label.set_hidden(true);
    label.append_child(&switch)?;
    document.body().ok_or("no body")?.append_child(&label)?;
    label.click();
    label.remove();
    Ok(())
}

fn file(bytes: &[u8], name: &str) -> Result<File, JsValue> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let options = FilePropertyBag::new();
    options.set_type(SHARED_TYPE);
    File::new_with_u8_array_sequence_and_options(&parts, name, &options)
}

fn share_data(file: &File) -> ShareData {
    let data = ShareData::new();
    data.set_files(&js_sys::Array::of1(file));
    data
}

fn document() -> Result<Document, JsValue> {
    Ok(web_sys::window()
        .and_then(|window| window.document())
        .ok_or("no document")?)
}

fn stem(file_name: &str) -> &str {
    file_name
        .rsplit_once('.')
        .map_or(file_name, |(stem, _)| stem)
}

fn name_in(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let file_name = stem(path.rsplit('/').next().unwrap_or_default());
    js_sys::decode_uri_component(file_name)
        .map(String::from)
        .unwrap_or_else(|_| file_name.to_owned())
}

fn requested_file() -> Option<String> {
    search_parameter("file")
}

pub fn debug_view() -> Option<String> {
    search_parameter("debug")
}

fn search_parameter(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search)
        .ok()?
        .get(name)
}

async fn fetch_bytes(url: &str) -> Result<Vec<u8>, JsValue> {
    let window = web_sys::window().ok_or("no global window")?;
    let response: Response = JsFuture::from(window.fetch_with_str(url))
        .await?
        .dyn_into()?;
    if !response.ok() {
        return Err(format!("HTTP {}", response.status()).into());
    }
    let buffer = JsFuture::from(response.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}
