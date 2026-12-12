use egui::{
    pos2, vec2, Align, Align2, Color32, Context, FontId, Frame, Id, Layout, Margin, Modal, Painter,
    Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, WidgetType,
};

use super::{IssueLink, Report};
use crate::gui::style::{Chrome, PANEL_RADIUS};
use crate::gui::text_field::{covered_by_keyboard, text_field, Lines};
use crate::gui::widgets::close_button;
use crate::links;
use crate::rendering::Theme;

const DIALOG_WIDTH: f32 = 300.0;
const DIALOG_PADDING: i8 = 20;
const SCREEN_MARGIN: f32 = 16.0;
const ROW_HEIGHT: f32 = 44.0;
const ROW_RADIUS: u8 = 8;
const BOX_SIZE: f32 = 20.0;
const BOX_RADIUS: u8 = 6;
const BUTTON_HEIGHT: f32 = 36.0;
const BUTTON_RADIUS: u8 = 10;
const COMMENT_ROWS: usize = 3;
const REPORT_HEIGHT: f32 = 200.0;
const CLOSE_SIZE: f32 = 32.0;
const CLOSE_ICON: f32 = 18.0;
const COMMENT: &str = "report comment";
const CLOSE: &str = "report close";
const DISCARD_PROMPT: &str = "report discard";

pub const TITLE: &str = "Send feedback";
pub const TEXT_CHANGES: &str = "Text changes";
pub const SIMULATION_FILE: &str = "Simulation file";
pub const DOWNLOAD: &str = "Download";
pub const SHOW_REPORT: &str = "Show report";
pub const HIDE_REPORT: &str = "Hide report";
pub const COPY: &str = "Copy";
pub const OPEN_ISSUE: &str = "Open issue";
pub const RECOMMENDED: &str = "Recommended";
pub const COPIED: &str = "Copied the report.";
pub const DISCARD_COMMENT: &str = "Discard your comment?";
pub const DISCARD: &str = "Discard";
pub const KEEP_EDITING: &str = "Keep editing";
const COPY_FAILED: &str = "Could not copy the report.";
const PASTE_INTO_ISSUE: &str = "Too long for a link: copy the report and paste it into the issue.";

#[derive(Debug, PartialEq)]
pub enum ReportChoice {
    Close,
    SaveFile,
}

enum Status {
    Quiet,
    Copied(String),
    CopyFailed,
    PasteIntoIssue,
}

enum Answer {
    Discard,
    KeepEditing,
}

pub struct ReportDialog {
    report: Report,
    report_shown: bool,
    status: Status,
    asking_to_discard: bool,
}

impl ReportDialog {
    pub fn new(report: Report) -> ReportDialog {
        ReportDialog {
            report,
            report_shown: false,
            status: Status::Quiet,
            asking_to_discard: false,
        }
    }

    pub fn report(&self) -> &Report {
        &self.report
    }

    pub fn file_saved(&mut self) {
        self.report.file_saved = true;
    }

    pub fn show(&mut self, context: &Context, theme: Theme) -> Option<ReportChoice> {
        if links::take_copy_failure() {
            self.status = Status::CopyFailed;
        }
        let chrome = Chrome::of(theme);
        let screen = context.content_rect();
        let width = DIALOG_WIDTH.min(screen.width() - 2.0 * SCREEN_MARGIN);
        let inner = 2.0 * DIALOG_PADDING as f32;
        let height = screen.height() - 2.0 * SCREEN_MARGIN - inner - covered_by_keyboard();
        let above_keyboard = vec2(0.0, -covered_by_keyboard() / 2.0);
        let modal = Modal::new(Id::new("report"))
            .area(
                Modal::default_area(Id::new("report"))
                    .anchor(Align2::CENTER_CENTER, above_keyboard),
            )
            .frame(frame(chrome))
            .show(context, |ui| {
                ui.set_width(width - inner);
                ui.set_max_height(height.max(ROW_HEIGHT));
                ui.style_mut().interaction.selectable_labels = false;
                let closed = heading(ui, chrome);
                let choice = ScrollArea::vertical()
                    .show(ui, |ui| self.contents(ui, chrome))
                    .inner;
                match closed {
                    true => Some(ReportChoice::Close),
                    false => choice,
                }
            });
        let choice = match modal.should_close() {
            true => Some(ReportChoice::Close),
            false => modal.inner,
        };
        let choice = match choice {
            Some(ReportChoice::Close) if !self.report.comment.trim().is_empty() => {
                context.memory_mut(|memory| memory.surrender_focus(Id::new(COMMENT)));
                self.asking_to_discard = true;
                None
            }
            choice => choice,
        };
        match self.asking_to_discard {
            true => self.ask_to_discard(context, chrome, width - inner),
            false => choice,
        }
    }

    fn ask_to_discard(
        &mut self,
        context: &Context,
        chrome: &Chrome,
        width: f32,
    ) -> Option<ReportChoice> {
        let mut answer = None;
        let modal = Modal::new(Id::new(DISCARD_PROMPT))
            .frame(frame(chrome))
            .show(context, |ui| {
                ui.set_width(width);
                ui.style_mut().interaction.selectable_labels = false;
                ui.label(RichText::new(DISCARD_COMMENT).size(18.0).color(chrome.text));
                ui.add_space(16.0);
                buttons(ui, |ui| {
                    if button(ui, DISCARD, chrome.on_accent, chrome.danger).clicked() {
                        answer = Some(Answer::Discard);
                    }
                    if button(ui, KEEP_EDITING, chrome.text, chrome.raised).clicked() {
                        answer = Some(Answer::KeepEditing);
                    }
                });
            });
        let answer = match modal.should_close() {
            true => Some(Answer::KeepEditing),
            false => answer,
        };
        match answer {
            Some(Answer::Discard) => Some(ReportChoice::Close),
            Some(Answer::KeepEditing) => {
                self.asking_to_discard = false;
                None
            }
            None => None,
        }
    }

    fn contents(&mut self, ui: &mut Ui, chrome: &Chrome) -> Option<ReportChoice> {
        let mut choice = None;
        let simulation = self.report.simulation();
        let about = match self.report.copy() {
            Some(_) => format!("On “{simulation}”, a copy of an example"),
            None => format!("On “{simulation}”"),
        };
        ui.label(RichText::new(about).size(13.5).color(chrome.subtext));
        ui.add_space(14.0);
        field_label(ui, chrome, "Include");
        let texts = self.report.text_changes().len();
        let detail = match (self.report.copy(), texts) {
            (None, _) => "Only for copies of examples".to_owned(),
            (Some(_), 0) => "No text changed".to_owned(),
            (Some(_), 1) => "1 text changed".to_owned(),
            (Some(_), texts) => format!("{texts} texts changed"),
        };
        let recommended = self.report.recommends_texts();
        let row = CheckRow {
            title: TEXT_CHANGES,
            detail: &detail,
            recommended,
            enabled: texts > 0,
        };
        row.show(ui, chrome, &mut self.report.texts_included);
        let others = self.report.other_changes();
        let detail = match (self.report.copy(), others.is_empty()) {
            (Some(_), false) => format!("Shows what the text can’t: {}", others.join(", ")),
            (Some(_), true) => "Not needed: nothing else changed".to_owned(),
            (None, _) => "Helps when the problem depends on this simulation".to_owned(),
        };
        if file_row(ui, chrome, self.report.recommends_file(), &detail) {
            choice = Some(ReportChoice::SaveFile);
        }
        ui.add_space(10.0);
        field_label(ui, chrome, "Comment");
        text_field(
            ui,
            Id::new(COMMENT),
            &mut self.report.comment,
            Lines::Many,
            |edit| {
                edit.desired_width(f32::INFINITY)
                    .desired_rows(COMMENT_ROWS)
                    .font(FontId::proportional(15.0))
                    .background_color(chrome.raised)
                    .hint_text("What should change? (optional)")
            },
        );
        let text = self.report.text();
        let toggle = match self.report_shown {
            true => HIDE_REPORT,
            false => SHOW_REPORT,
        };
        let toggled = ui.add(
            egui::Button::new(RichText::new(toggle).size(13.5).color(chrome.accent)).frame(false),
        );
        if toggled.clicked() {
            self.report_shown = !self.report_shown;
        }
        if self.report_shown {
            Frame::new()
                .fill(chrome.raised)
                .corner_radius(BUTTON_RADIUS)
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("report text")
                        .max_height(REPORT_HEIGHT)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&text)
                                    .monospace()
                                    .size(12.0)
                                    .color(chrome.text),
                            );
                        });
                });
        }
        ui.add_space(14.0);
        buttons(ui, |ui| {
            let copy = button(ui, COPY, chrome.on_accent, chrome.accent);
            links::copy_on_click(&copy, &text);
            if copy.clicked() {
                self.status = Status::Copied(text.clone());
            }
            let link = self.report.issue_link();
            let url = match &link {
                IssueLink::WithReport(url) | IssueLink::AskingToPaste(url) => url,
            };
            let open = button(ui, OPEN_ISSUE, chrome.text, chrome.raised);
            links::open_on_click(&open, url);
            if open.clicked() {
                self.status = match link {
                    IssueLink::WithReport(_) => Status::Quiet,
                    IssueLink::AskingToPaste(_) => Status::PasteIntoIssue,
                };
            }
        });
        let message = match &self.status {
            Status::Copied(copied) if *copied == text => Some(COPIED),
            Status::Copied(_) | Status::Quiet => None,
            Status::CopyFailed => Some(COPY_FAILED),
            Status::PasteIntoIssue => Some(PASTE_INTO_ISSUE),
        };
        if let Some(message) = message {
            ui.add_space(8.0);
            ui.label(RichText::new(message).size(13.0).color(chrome.subtext));
        }
        choice
    }
}

struct CheckRow<'a> {
    title: &'a str,
    detail: &'a str,
    recommended: bool,
    enabled: bool,
}

impl CheckRow<'_> {
    fn show(&self, ui: &mut Ui, chrome: &Chrome, checked: &mut bool) {
        let background = ui.painter().add(Shape::Noop);
        let shown = *checked && self.enabled;
        let mut response = ui
            .scope_builder(UiBuilder::new().sense(Sense::click()), |ui| {
                if !self.enabled {
                    ui.multiply_opacity(0.45);
                }
                ui.set_min_height(ROW_HEIGHT);
                ui.horizontal_top(|ui| {
                    ui.add_space(2.0);
                    let (square, _) =
                        ui.allocate_exact_size(vec2(BOX_SIZE, BOX_SIZE), Sense::hover());
                    paint_box(ui.painter(), square, shown, chrome);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        title_with_tag(ui, chrome, self.title, self.recommended);
                        ui.label(RichText::new(self.detail).size(13.0).color(chrome.subtext));
                    });
                });
            })
            .response;
        if self.enabled && response.hovered() {
            ui.painter().set(
                background,
                Shape::rect_filled(
                    response.rect.expand2(vec2(6.0, 4.0)),
                    ROW_RADIUS,
                    chrome.raised,
                ),
            );
        }
        if self.enabled && response.clicked() {
            *checked = !*checked;
            response.mark_changed();
        }
        let title = self.title;
        let enabled = self.enabled;
        response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, shown, title));
    }
}

fn paint_box(painter: &Painter, square: Rect, checked: bool, chrome: &Chrome) {
    match checked {
        true => {
            painter.rect_filled(square, BOX_RADIUS, chrome.accent);
            let at = |x: f32, y: f32| square.min + vec2(x, y) * square.width();
            painter.add(Shape::line(
                vec![at(0.25, 0.53), at(0.43, 0.71), at(0.77, 0.3)],
                Stroke::new(2.2_f32, chrome.on_accent),
            ));
        }
        false => {
            painter.rect_filled(square, BOX_RADIUS, chrome.raised);
            painter.rect_stroke(
                square,
                BOX_RADIUS,
                Stroke::new(1.5_f32, chrome.border),
                StrokeKind::Inside,
            );
        }
    }
}

fn frame(chrome: &Chrome) -> Frame {
    Frame::new()
        .fill(chrome.panel)
        .corner_radius(PANEL_RADIUS)
        .inner_margin(DIALOG_PADDING)
}

fn heading(ui: &mut Ui, chrome: &Chrome) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), CLOSE_SIZE), Sense::hover());
    ui.new_child(
        UiBuilder::new()
            .max_rect(row)
            .layout(Layout::left_to_right(Align::Center)),
    )
    .label(RichText::new(TITLE).size(18.0).color(chrome.text));
    let close = Rect::from_center_size(
        pos2(row.right() - CLOSE_ICON / 2.0, row.center().y),
        Vec2::splat(CLOSE_SIZE),
    );
    close_button(ui, chrome, close, Id::new(CLOSE)).clicked()
}

fn file_row(ui: &mut Ui, chrome: &Chrome, recommended: bool, detail: &str) -> bool {
    ui.add_space(6.0);
    title_with_tag(ui, chrome, SIMULATION_FILE, recommended);
    ui.label(RichText::new(detail).size(13.0).color(chrome.subtext));
    ui.add_space(6.0);
    ui.horizontal(|ui| button(ui, DOWNLOAD, chrome.text, chrome.raised).clicked())
        .inner
}

fn title_with_tag(ui: &mut Ui, chrome: &Chrome, title: &str, recommended: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(title).size(15.0).color(chrome.text));
        if recommended {
            Frame::new()
                .fill(chrome.raised)
                .corner_radius(BOX_RADIUS)
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(RECOMMENDED).size(11.0).color(chrome.accent));
                });
        }
    });
}

fn field_label(ui: &mut Ui, chrome: &Chrome, text: &str) {
    ui.label(RichText::new(text).size(13.5).color(chrome.subtext));
    ui.add_space(2.0);
}

fn buttons(ui: &mut Ui, add_buttons: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), BUTTON_HEIGHT),
        Layout::right_to_left(Align::Center),
        add_buttons,
    );
}

fn button(ui: &mut Ui, label: &str, text: Color32, fill: Color32) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).size(15.0).color(text))
            .fill(fill)
            .corner_radius(BUTTON_RADIUS)
            .min_size(vec2(88.0, BUTTON_HEIGHT)),
    )
}

#[cfg(test)]
mod tests {
    use egui::{pos2, Event, FullOutput, Key, PointerButton, Pos2, RawInput};

    use super::*;
    use crate::examples::Example;
    use crate::landing::about::Build;
    use crate::report::changes::{Changes, Counts, Text, TextChange};
    use crate::report::ExampleCopy;

    const PHONE: egui::Vec2 = vec2(390.0, 760.0);

    struct Harness {
        context: Context,
        dialog: ReportDialog,
        output: Option<FullOutput>,
        choice: Option<ReportChoice>,
        opened_urls: Vec<String>,
    }

    impl Harness {
        fn new(changes: Option<Changes>) -> Harness {
            let example: &'static Example = crate::examples::find("summation.neuronify").unwrap();
            let copy = changes.map(|changes| ExampleCopy { example, changes });
            let report = Report::new("Summation".to_owned(), copy, "2.0.0", Build::Release);
            let mut harness = Harness {
                context: Context::default(),
                dialog: ReportDialog::new(report),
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
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, PHONE)),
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

        fn text_position(&self, text: &str) -> Option<Pos2> {
            self.output
                .as_ref()?
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    Shape::Text(shape) if shape.galley.text() == text => {
                        Some(Rect::from_min_size(shape.pos, shape.galley.size()).center())
                    }
                    _ => None,
                })
        }

        fn shows(&self, text: &str) -> bool {
            self.text_position(text).is_some()
        }

        fn click_text(&mut self, text: &str) {
            let position = self
                .text_position(text)
                .unwrap_or_else(|| panic!("{text} is not on screen"));
            self.click_at(position);
        }

        fn click_close(&mut self) {
            let close = self.context.read_response(Id::new(CLOSE)).unwrap();
            self.click_at(close.rect.center());
        }

        fn press_escape(&mut self) {
            self.frame(vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]);
            self.frame(vec![]);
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

    fn text_fix() -> Changes {
        Changes {
            texts: vec![TextChange::Edited {
                text: Text::Note,
                before: "Fires once.".to_owned(),
                after: "Fires one spike.".to_owned(),
            }],
            ..Changes::default()
        }
    }

    #[test]
    fn a_text_fix_is_ticked_and_leaves_the_report_when_unticked() {
        let mut harness = Harness::new(Some(text_fix()));
        assert!(harness.shows(RECOMMENDED));
        assert!(harness.shows("Not needed: nothing else changed"));
        harness.click_text(SHOW_REPORT);
        let shown = |harness: &Harness| harness.dialog.report().text();
        assert!(shown(&harness).contains("+ Fires one spike."));
        assert!(harness.shows(&shown(&harness)));
        harness.click_text(TEXT_CHANGES);
        assert!(!shown(&harness).contains("Fires one spike."));
        assert!(harness.shows(&shown(&harness)));
    }

    #[test]
    fn download_asks_for_the_file_and_the_report_then_mentions_it() {
        let moved = Changes {
            elements: Counts {
                moved: 2,
                ..Counts::default()
            },
            ..Changes::default()
        };
        let mut harness = Harness::new(Some(moved));
        assert!(harness.shows("Shows what the text can’t: 2 elements moved"));
        harness.click_text(DOWNLOAD);
        assert_eq!(harness.choice, Some(ReportChoice::SaveFile));
        harness.dialog.file_saved();
        assert!(harness
            .dialog
            .report()
            .text()
            .ends_with("The edited file is attached."));
    }

    #[test]
    fn open_issue_opens_a_new_issue_with_the_report() {
        let mut harness = Harness::new(None);
        assert!(!harness.shows(RECOMMENDED));
        harness.click_text(TEXT_CHANGES);
        assert!(!harness.dialog.report().texts_included);
        harness.click_text(OPEN_ISSUE);
        let [url] = &harness.opened_urls[..] else {
            panic!("opened {:?}", harness.opened_urls);
        };
        assert!(url.starts_with(
            "https://github.com/dragly/neuronify/issues/new?title=Feedback%20on%20Summation"
        ));
        assert!(url.contains("Simulation%3A%20Summation%0AApp"));
    }

    #[test]
    fn the_x_closes_the_dialog_when_no_comment_is_written() {
        let mut harness = Harness::new(None);
        harness.dialog.report.comment = "  ".to_owned();
        harness.click_close();
        assert_eq!(harness.choice, Some(ReportChoice::Close));
    }

    #[test]
    fn closing_with_a_comment_asks_before_discarding_it() {
        let mut harness = Harness::new(Some(text_fix()));
        harness.dialog.report.comment = "Clearer wording.".to_owned();
        harness.click_close();
        assert!(harness.shows(DISCARD_COMMENT));
        harness.click_text(KEEP_EDITING);
        assert!(!harness.shows(DISCARD_COMMENT));
        harness.press_escape();
        assert!(harness.shows(DISCARD_COMMENT));
        harness.press_escape();
        assert!(!harness.shows(DISCARD_COMMENT));
        harness.click_at(pos2(4.0, 4.0));
        assert!(harness.shows(DISCARD_COMMENT));
        assert_eq!(harness.choice, None);
        assert_eq!(harness.dialog.report().comment, "Clearer wording.");
        harness.click_text(DISCARD);
        assert_eq!(harness.choice, Some(ReportChoice::Close));
    }
}
