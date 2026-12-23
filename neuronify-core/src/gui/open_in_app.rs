use egui::{
    vec2, Align2, Context, FontId, Id, Painter, Rect, Response, RichText, Sense, Shape, Stroke, Ui,
    Vec2,
};

use super::dialog::{self, button};
use super::style::Chrome;
use super::Saving;
use crate::links;
use crate::rendering::Theme;

const NUMBER_SIZE: f32 = 24.0;
const STEP_GAP: f32 = 14.0;
const CLOSE: &str = "open in app close";

pub const TITLE: &str = "Open in Neuronify";
pub const INTRO: &str = "Edits on this page are not kept. To go on in the full app:";
pub const SAVE_STEP: &str = "Save the simulation as a file.";
pub const SAVE: &str = "Save…";
pub const SHARE: &str = "Share…";
pub const OPEN_STEP: &str = "Open Neuronify in a new tab.";
pub const OPEN: &str = "Open Neuronify";
pub const PICK_STEP: &str = "There, choose Open… and pick the file.";

#[derive(Debug, PartialEq)]
pub enum OpenInAppChoice {
    Close,
    SaveFile,
}

pub struct OpenInAppDialog {
    app: String,
    saving: Saving,
    saved: bool,
    opened: bool,
}

impl OpenInAppDialog {
    pub fn new(app: String, saving: Saving) -> OpenInAppDialog {
        OpenInAppDialog {
            app,
            saving,
            saved: false,
            opened: false,
        }
    }

    pub fn file_saved(&mut self) {
        self.saved = true;
    }

    pub fn show(&mut self, context: &Context, theme: Theme) -> Option<OpenInAppChoice> {
        let chrome = Chrome::of(theme);
        let shown = dialog::show(
            context,
            Id::new("open in app"),
            chrome,
            TITLE,
            Id::new(CLOSE),
            |ui| self.steps(ui, chrome),
        );
        match shown.closed {
            true => Some(OpenInAppChoice::Close),
            false => shown.inner,
        }
    }

    fn steps(&mut self, ui: &mut Ui, chrome: &Chrome) -> Option<OpenInAppChoice> {
        let mut choice = None;
        ui.label(RichText::new(INTRO).size(13.5).color(chrome.subtext));
        ui.add_space(STEP_GAP);
        let save = match self.saving {
            Saving::Share => SHARE,
            Saving::Save | Saving::SaveOrShare => SAVE,
        };
        let next = |done: bool| match done {
            true => (chrome.text, chrome.raised),
            false => (chrome.on_accent, chrome.accent),
        };
        step(ui, chrome, 1, self.saved, SAVE_STEP, |ui| {
            let (text, fill) = next(self.saved);
            if action(ui, |ui| button(ui, save, text, fill)).clicked() {
                choice = Some(OpenInAppChoice::SaveFile);
            }
        });
        step(ui, chrome, 2, self.opened, OPEN_STEP, |ui| {
            let (text, fill) = next(self.opened || !self.saved);
            let open = action(ui, |ui| button(ui, OPEN, text, fill));
            links::open_on_click(&open, &self.app);
            if open.clicked() {
                self.opened = true;
            }
        });
        step(ui, chrome, 3, false, PICK_STEP, |_| {});
        choice
    }
}

fn step(
    ui: &mut Ui,
    chrome: &Chrome,
    number: usize,
    done: bool,
    text: &str,
    action: impl FnOnce(&mut Ui),
) {
    ui.horizontal_top(|ui| {
        let (disc, _) = ui.allocate_exact_size(Vec2::splat(NUMBER_SIZE), Sense::hover());
        paint_number(ui.painter(), disc, number, done, chrome);
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.add_space(2.0);
            ui.label(RichText::new(text).size(15.0).color(chrome.text));
            action(ui);
        });
    });
    ui.add_space(STEP_GAP);
}

fn action(ui: &mut Ui, add_button: impl FnOnce(&mut Ui) -> Response) -> Response {
    ui.add_space(6.0);
    ui.horizontal(add_button).inner
}

fn paint_number(painter: &Painter, disc: Rect, number: usize, done: bool, chrome: &Chrome) {
    let radius = disc.width() / 2.0;
    match done {
        true => {
            painter.circle_filled(disc.center(), radius, chrome.accent);
            let at = |x: f32, y: f32| disc.min + vec2(x, y) * disc.width();
            painter.add(Shape::line(
                vec![at(0.3, 0.52), at(0.44, 0.66), at(0.71, 0.36)],
                Stroke::new(2.0_f32, chrome.on_accent),
            ));
        }
        false => {
            painter.circle_filled(disc.center(), radius, chrome.raised);
            painter.text(
                disc.center(),
                Align2::CENTER_CENTER,
                number.to_string(),
                FontId::proportional(13.0),
                chrome.text,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{pos2, Event, FullOutput, Key, PointerButton, Pos2, RawInput};

    use super::*;

    const EMBED: Vec2 = vec2(640.0, 400.0);
    const APP: &str = "https://example.org/neuronify/v2.0/";

    struct Harness {
        context: Context,
        dialog: OpenInAppDialog,
        screen: Vec2,
        output: Option<FullOutput>,
        choice: Option<OpenInAppChoice>,
        opened_urls: Vec<String>,
    }

    impl Harness {
        fn new(saving: Saving, screen: Vec2) -> Harness {
            let mut harness = Harness {
                context: Context::default(),
                dialog: OpenInAppDialog::new(APP.to_owned(), saving),
                screen,
                output: None,
                choice: None,
                opened_urls: Vec::new(),
            };
            for _ in 0..3 {
                harness.frame(vec![]);
            }
            harness
        }

        fn frame(&mut self, events: Vec<Event>) {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.screen)),
                events,
                ..Default::default()
            };
            let Harness {
                context,
                dialog,
                choice,
                ..
            } = self;
            let output = context.run_ui(input, |ui| {
                if let Some(chosen) = dialog.show(ui.ctx(), Theme::Dark) {
                    *choice = Some(chosen);
                }
            });
            for command in &output.platform_output.commands {
                if let egui::OutputCommand::OpenUrl(open) = command {
                    self.opened_urls.push(open.url.clone());
                }
            }
            self.output = Some(output);
        }

        fn text_rect(&self, text: &str) -> Option<Rect> {
            self.output
                .as_ref()?
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    Shape::Text(shape) if shape.galley.text() == text => Some(
                        Rect::from_min_size(shape.pos, shape.galley.size())
                            .intersect(clipped.clip_rect),
                    ),
                    _ => None,
                })
                .filter(|rect| rect.is_positive())
        }

        fn shows(&self, text: &str) -> bool {
            self.text_rect(text).is_some()
        }

        fn click_text(&mut self, text: &str) {
            let rect = self
                .text_rect(text)
                .unwrap_or_else(|| panic!("{text} is not on screen"));
            self.click_at(rect.center());
        }

        fn click_at(&mut self, position: Pos2) {
            let button = |pressed| Event::PointerButton {
                pos: position,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![Event::PointerMoved(position), button(true)]);
            self.frame(vec![button(false)]);
            self.frame(vec![Event::PointerMoved(pos2(0.0, 0.0))]);
        }
    }

    #[test]
    fn save_asks_for_the_file_and_then_checks_off_the_first_step() {
        let mut harness = Harness::new(Saving::Save, EMBED);
        assert!(harness.shows("1"));
        harness.click_text(SAVE);
        assert_eq!(harness.choice, Some(OpenInAppChoice::SaveFile));
        harness.dialog.file_saved();
        harness.frame(vec![]);
        assert!(!harness.shows("1"));
        assert!(harness.shows("2"));
    }

    #[test]
    fn open_neuronify_opens_the_app_beside_the_embed() {
        let mut harness = Harness::new(Saving::Save, EMBED);
        harness.click_text(OPEN);
        assert_eq!(harness.opened_urls, [APP]);
        assert!(!harness.shows("2"));
        assert_eq!(harness.choice, None);
    }

    #[test]
    fn share_takes_the_place_of_save_where_the_browser_only_shares() {
        let harness = Harness::new(Saving::Share, EMBED);
        assert!(harness.shows(SHARE));
        assert!(!harness.shows(SAVE));
        let harness = Harness::new(Saving::SaveOrShare, EMBED);
        assert!(harness.shows(SAVE));
        assert!(!harness.shows(SHARE));
    }

    #[test]
    fn every_step_fits_in_an_embed_of_the_default_height() {
        let harness = Harness::new(Saving::Save, EMBED);
        let last = harness.text_rect(PICK_STEP).unwrap();
        assert!(last.bottom() < EMBED.y, "{last:?}");
    }

    #[test]
    fn the_x_escape_and_a_tap_outside_close_the_dialog() {
        let mut harness = Harness::new(Saving::Save, EMBED);
        let close = harness.context.read_response(Id::new(CLOSE)).unwrap();
        harness.click_at(close.rect.center());
        assert_eq!(harness.choice, Some(OpenInAppChoice::Close));

        let mut harness = Harness::new(Saving::Save, EMBED);
        harness.frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
        assert_eq!(harness.choice, Some(OpenInAppChoice::Close));

        let mut harness = Harness::new(Saving::Save, EMBED);
        harness.click_at(pos2(4.0, 4.0));
        assert_eq!(harness.choice, Some(OpenInAppChoice::Close));
    }
}
