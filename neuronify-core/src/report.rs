pub mod changes;
pub mod dialog;

use crate::examples::Example;
use crate::landing::about::{Build, DEVELOPMENT_BUILD, SHORT_COMMIT, SOURCE_CODE};
use changes::{Changes, Text, TextChange};

const LONGEST_ISSUE_LINK: usize = 8000;
const HEADING: &str = "Neuronify feedback";
const PASTE_HERE: &str = "Paste the report from Neuronify here.";

pub struct ExampleCopy {
    pub example: &'static Example,
    pub changes: Changes,
}

pub struct Report {
    simulation: String,
    copy: Option<ExampleCopy>,
    app: String,
    pub comment: String,
    pub texts_included: bool,
    pub file_saved: bool,
}

#[derive(Debug, PartialEq)]
pub enum IssueLink {
    WithReport(String),
    AskingToPaste(String),
}

impl Report {
    pub fn new(
        simulation: String,
        copy: Option<ExampleCopy>,
        version: &str,
        build: Build,
    ) -> Report {
        let texts_included = copy
            .as_ref()
            .is_some_and(|copy| !copy.changes.texts.is_empty());
        Report {
            simulation,
            copy,
            app: app(version, build, platform()),
            comment: String::new(),
            texts_included,
            file_saved: false,
        }
    }

    pub fn simulation(&self) -> &str {
        &self.simulation
    }

    pub fn copy(&self) -> Option<&ExampleCopy> {
        self.copy.as_ref()
    }

    pub fn text_changes(&self) -> &[TextChange] {
        self.copy
            .as_ref()
            .map_or(&[], |copy| copy.changes.texts.as_slice())
    }

    pub fn recommends_texts(&self) -> bool {
        !self.text_changes().is_empty()
    }

    pub fn recommends_file(&self) -> bool {
        self.copy
            .as_ref()
            .is_some_and(|copy| copy.changes.beyond_text())
    }

    pub fn other_changes(&self) -> Vec<String> {
        self.copy
            .as_ref()
            .map_or_else(Vec::new, |copy| other_changes(&copy.changes))
    }

    pub fn text(&self) -> String {
        let mut lines = vec![HEADING.to_owned()];
        lines.push(match &self.copy {
            Some(copy) => format!(
                "Simulation: {}, a copy of the example {}",
                self.simulation,
                copy.example.file()
            ),
            None => format!("Simulation: {}", self.simulation),
        });
        lines.push(format!("App: {}", self.app));
        let comment = self.comment.trim();
        if !comment.is_empty() {
            lines.extend([String::new(), "Comment".to_owned(), comment.to_owned()]);
        }
        let texts = self.text_changes();
        if self.texts_included && !texts.is_empty() {
            lines.extend([String::new(), "Text changes".to_owned()]);
            lines.extend(texts.iter().flat_map(change_lines));
        }
        let others = self.other_changes();
        if !others.is_empty() {
            lines.extend([
                String::new(),
                format!("Other changes: {}", others.join(", ")),
            ]);
        }
        if self.file_saved {
            lines.extend([String::new(), "The edited file is attached.".to_owned()]);
        }
        lines.join("\n")
    }

    pub fn issue_link(&self) -> IssueLink {
        let title = format!("Feedback on {}", self.simulation);
        let whole = issue_link(&title, &self.text());
        match whole.len() <= LONGEST_ISSUE_LINK {
            true => IssueLink::WithReport(whole),
            false => IssueLink::AskingToPaste(issue_link(&title, PASTE_HERE)),
        }
    }
}

fn app(version: &str, build: Build, platform: &str) -> String {
    match build {
        Build::Release => format!("Neuronify {version}, {platform}"),
        Build::Development { commit } => {
            let short = commit.get(..SHORT_COMMIT).unwrap_or(commit);
            format!("Neuronify {version}, {DEVELOPMENT_BUILD} {short}, {platform}")
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn platform() -> &'static str {
    match crate::web::is_ios() {
        true => "web on iOS",
        false => "web",
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn platform() -> &'static str {
    std::env::consts::OS
}

fn text_name(text: Text) -> &'static str {
    match text {
        Text::Note => "Note",
        Text::Label => "Label",
        Text::Description => "Description",
    }
}

fn change_lines(change: &TextChange) -> Vec<String> {
    let (heading, before, after) = match change {
        TextChange::Edited {
            text,
            before,
            after,
        } => (text_name(*text).to_owned(), Some(before), Some(after)),
        TextChange::Added { text, after } => {
            (format!("{} added", text_name(*text)), None, Some(after))
        }
        TextChange::Removed { text, before } => {
            (format!("{} removed", text_name(*text)), Some(before), None)
        }
    };
    std::iter::once(heading)
        .chain(marked("-", before))
        .chain(marked("+", after))
        .collect()
}

fn marked<'a>(mark: &'static str, text: Option<&'a String>) -> impl Iterator<Item = String> + 'a {
    text.into_iter()
        .flat_map(|text| text.lines())
        .map(move |line| format!("{mark} {line}"))
}

fn other_changes(changes: &Changes) -> Vec<String> {
    let counts = changes.elements;
    let mut others: Vec<String> = [
        (counts.added, "added"),
        (counts.removed, "removed"),
        (counts.moved, "moved"),
        (counts.edited, "edited"),
    ]
    .into_iter()
    .filter(|&(count, _)| count > 0)
    .map(|(count, what)| match count {
        1 => format!("1 element {what}"),
        count => format!("{count} elements {what}"),
    })
    .collect();
    if changes.wiring > 0 {
        others.push("connections changed".to_owned());
    }
    if changes.settings > 0 {
        others.push("settings changed".to_owned());
    }
    others
}

fn issue_link(title: &str, body: &str) -> String {
    format!(
        "{SOURCE_CODE}/issues/new?title={}&body={}",
        encoded(title),
        encoded(body)
    )
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use changes::Counts;

    fn summation() -> &'static Example {
        crate::examples::find("summation.neuronify").unwrap()
    }

    fn copy(changes: Changes) -> Report {
        let copy = ExampleCopy {
            example: summation(),
            changes,
        };
        Report::new("Summation".to_owned(), Some(copy), "2.0.0", Build::Release)
    }

    fn note_fixed() -> TextChange {
        TextChange::Edited {
            text: Text::Note,
            before: "Fires once.\nThen rests.".to_owned(),
            after: "Fires one spike.\nThen rests.".to_owned(),
        }
    }

    #[test]
    fn a_text_fix_is_included_and_needs_no_file() {
        let mut report = copy(Changes {
            texts: vec![note_fixed()],
            ..Changes::default()
        });
        report.comment = "  Clearer wording.  ".to_owned();
        assert!(report.texts_included && report.recommends_texts());
        assert!(!report.recommends_file());
        let app = app("2.0.0", Build::Release, platform());
        assert_eq!(
            report.text(),
            format!(
                "Neuronify feedback\n\
                 Simulation: Summation, a copy of the example summation.neuronify\n\
                 App: {app}\n\
                 \n\
                 Comment\n\
                 Clearer wording.\n\
                 \n\
                 Text changes\n\
                 Note\n\
                 - Fires once.\n\
                 - Then rests.\n\
                 + Fires one spike.\n\
                 + Then rests."
            )
        );
    }

    #[test]
    fn changes_beyond_text_recommend_the_file_and_are_summed_up() {
        let mut report = copy(Changes {
            texts: Vec::new(),
            elements: Counts {
                added: 1,
                removed: 0,
                moved: 2,
                edited: 0,
            },
            wiring: 3,
            settings: 0,
        });
        assert!(!report.texts_included && report.recommends_file());
        report.file_saved = true;
        assert!(report.text().ends_with(
            "\n\nOther changes: 1 element added, 2 elements moved, connections changed\n\n\
             The edited file is attached."
        ));
    }

    #[test]
    fn a_left_out_text_fix_stays_out_of_the_report() {
        let mut report = copy(Changes {
            texts: vec![note_fixed()],
            ..Changes::default()
        });
        report.texts_included = false;
        assert!(!report.text().contains("Fires one spike."));
    }

    #[test]
    fn an_own_simulation_has_no_comparison() {
        let report = Report::new("My circuit".to_owned(), None, "2.0.0", Build::Release);
        assert!(!report.recommends_texts() && !report.recommends_file());
        assert!(report.text().contains("\nSimulation: My circuit\n"));
    }

    #[test]
    fn the_development_build_shows_its_short_commit() {
        let build = Build::Development {
            commit: "c5a5608d1234567890",
        };
        assert_eq!(
            app("2.0.0", build, "linux"),
            "Neuronify 2.0.0, development build c5a5608d, linux"
        );
    }

    #[test]
    fn the_issue_link_carries_the_report_unless_it_is_too_long() {
        let mut report = copy(Changes::default());
        report.comment = "Café & 100%".to_owned();
        let IssueLink::WithReport(link) = report.issue_link() else {
            panic!("a short report did not fit in the link");
        };
        assert!(link.starts_with(
            "https://github.com/dragly/neuronify/issues/new?title=Feedback%20on%20Summation&body="
        ));
        assert!(link.contains("Caf%C3%A9%20%26%20100%25"));
        report.comment = "x".repeat(LONGEST_ISSUE_LINK);
        assert_eq!(
            report.issue_link(),
            IssueLink::AskingToPaste(format!(
                "https://github.com/dragly/neuronify/issues/new?title=Feedback%20on%20Summation&body={}",
                encoded(PASTE_HERE)
            ))
        );
    }
}
