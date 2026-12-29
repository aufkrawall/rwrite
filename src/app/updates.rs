//! Asks GitHub for the number of the latest version. Nothing is downloaded or sent.

use std::time::{SystemTime, UNIX_EPOCH};

use super::{App, Job, dialogs::Dialog, files};
use crate::{i18n::text, platform};

const HOST: &str = "api.github.com";
const PATH: &str = "/repos/aufkrawall/rwrite/releases/latest";
pub const PAGE: &str = "https://github.com/aufkrawall/rwrite/releases/latest";
const DAY: u64 = 24 * 60 * 60;

#[derive(Default)]
pub struct Updates {
    /// The daily question was asked or was not due.
    started: bool,
    pub running: bool,
    /// The user has asked, so that the answer is shown in any case.
    asked: bool,
    pub answer: Option<String>,
}

fn now() -> u64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| time.as_secs())
}

/// The value of `"tag_name"`. The rest of the answer does not matter.
fn version_in(answer: &str) -> Option<&str> {
    let (_, rest) = answer.split_once("\"tag_name\"")?;
    let (_, rest) = rest.split_once('"')?;
    let (tag, _) = rest.split_once('"')?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    numbers(version).map(|_| version)
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

fn is_newer(version: &str) -> bool {
    numbers(version) > numbers(env!("CARGO_PKG_VERSION"))
}

impl App {
    /// Once a day, a moment after the start.
    pub(super) fn check_for_updates(&mut self) {
        if self.updates.started
            || !self.settings.check_updates
            || self.context.input(|i| i.time) < 3.0
        {
            if !self.updates.started && self.settings.check_updates {
                self.context
                    .request_repaint_after(std::time::Duration::from_secs(4));
            }
            return;
        }
        self.updates.started = true;
        if now().abs_diff(self.memory.update_check) < DAY {
            return;
        }
        self.ask_for_version();
    }

    pub(super) fn check_updates_now(&mut self) {
        self.updates.asked = true;
        self.updates.answer = None;
        self.dialog = Some(Dialog::About);
        self.ask_for_version();
    }

    fn ask_for_version(&mut self) {
        if self.updates.running {
            return;
        }
        self.updates.running = true;
        files::spawn(&self.jobs, &self.context, |send| {
            let answer = platform::https_get(HOST, PATH).map_err(|error| error.to_string());
            send(Job::Update(answer));
        });
    }

    pub(super) fn update_answer(&mut self, result: Result<String, String>) {
        self.updates.running = false;
        self.memory.update_check = now();
        match result.as_deref().map(version_in) {
            Ok(Some(version)) if is_newer(version) => {
                version.clone_into(&mut self.memory.update_found);
                if self.updates.asked {
                    self.memory.update_dismissed.clear();
                }
            }
            Ok(Some(_)) => {
                self.memory.update_found.clear();
                self.updates.answer = Some(text().up_to_date.to_owned());
            }
            _ => self.updates.answer = Some(text().check_failed.to_owned()),
        }
        self.memory.save();
    }

    /// The newer version, unless the user does not want to see it.
    pub(super) fn update_to_show(&self) -> Option<&str> {
        let found = &self.memory.update_found;
        let show = is_newer(found)
            && self.memory.update_dismissed != *found
            && (self.settings.check_updates || self.updates.asked);
        show.then_some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        let answer = r#"{"url": "x", "tag_name": "v12.0.3", "name": "y"}"#;
        assert_eq!(version_in(answer), Some("12.0.3"));
        assert_eq!(version_in(r#"{"tag_name": "nonsense"}"#), None);
        assert_eq!(version_in(r#"{"message": "Not Found"}"#), None);
        assert!(is_newer("999.0.0"));
        assert!(!is_newer("0.0.1"));
        assert!(!is_newer(env!("CARGO_PKG_VERSION")));
        assert!(!is_newer(""));
        assert!(numbers("0.10.0") > numbers("0.9.9"));
    }

    #[test]
    fn asking_by_hand_always_gets_an_answer() {
        let settings = crate::settings::Settings {
            check_updates: false,
            ..Default::default()
        };
        let mut app = App::for_test(&egui::Context::default(), settings);
        app.updates.running = true; // no question to the network
        app.memory.update_found = "999.0.0".to_owned();
        assert_eq!(app.update_to_show(), None);
        app.check_updates_now();
        app.update_answer(Ok(r#"{"tag_name": "v999.0.1"}"#.to_owned()));
        assert_eq!(app.update_to_show(), Some("999.0.1"));
    }
}
