//! The recovery lock has its own prompt and result. It borrows the
//! full-screen keypad and grid without opening the data partition.

use super::*;
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Pin,
    Pattern,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompt {
    Start,
    Current,
    New,
    Repeat,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub prompt: Prompt,
    pub keys: Keys,
    pub checking: bool,
}

impl Access {
    pub fn at_start(self) -> bool {
        matches!(self.prompt, Prompt::Start | Prompt::Unreadable)
    }

    pub fn leave(self) -> Text {
        if self.at_start() { texts::reboot::target::POWER_OFF } else { texts::common::CANCEL }
    }

    pub fn note(self) -> Text {
        use texts::access::*;
        match self.prompt {
            Prompt::Start => UNLOCK,
            Prompt::Current => CURRENT,
            Prompt::New if self.keys == Keys::Pattern => NEW_PATTERN,
            Prompt::New => NEW_PIN,
            Prompt::Repeat => REPEAT,
            Prompt::Unreadable => FAILED,
        }
    }
}

/// The runtime can log effects without printing an answer.
#[derive(Clone, PartialEq)]
pub struct Answer(pub Zeroizing<String>);

impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Answer(..)")
    }
}

impl App {
    /// Use a fresh page stack, including on tablets. There is no home
    /// page behind this control, nor any previous user's lock.
    pub fn access(w: u32, h: u32, density: f32, prompt: Prompt, keys: Keys) -> Self {
        // Leave room for the keypad on short landscape panels too.
        let density = density.min(h as f32 / 680.0).min(w as f32 / 360.0);
        let mut app = Self::new(Screen::Decrypt, w, h, density);
        app.state.access = Some(Access { prompt, keys, checking: false });
        app.state.code = String::with_capacity(17);
        app.state.pattern = Vec::with_capacity(9);
        app
    }

    pub fn clear_answer(&mut self) {
        self.state.code.zeroize();
        self.state.pattern.zeroize();
        self.refresh();
    }

    pub fn access_saved(&mut self, enabled: bool, now: u64) {
        self.stir(now);
        self.state.access_enabled = enabled;
        self.refresh();
        self.say(self.state.lang.pick(texts::common::DONE), now);
    }

    pub fn access_failed(&mut self, now: u64) {
        self.say(self.state.lang.pick(texts::access::FAILED), now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    #[test]
    fn protection_is_optional_and_survives_screen_sleep_without_a_new_prompt() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Settings, W, H, PPD);
        let choices = |app: &mut App| {
            app.whole_frame(&f, &i).hits.iter().filter_map(|hit| match hit.action {
                Action::ChangeAccess(change) => Some(change),
                _ => None,
            }).collect::<Vec<_>>()
        };
        assert_eq!(choices(&mut app), [Change::Pin, Change::Pattern]);
        app.access_saved(true, 0);
        app.sleep(1);
        app.wake(2);
        assert_eq!(app.screen(), Screen::Settings);
        assert!(app.state.access.is_none());
        assert_eq!(choices(&mut app), [Change::Pin, Change::Pattern, Change::Off]);
        app.access_saved(false, 3);
        assert_eq!(choices(&mut app), [Change::Pin, Change::Pattern]);
    }

    #[test]
    fn startup_has_no_skip_sidebar_data_or_screenshot() {
        let (f, i) = (fonts(), info());
        for (w, h) in [(W, H), (2560, 1600)] {
            let mut app = App::access(w, h, 2.0, Prompt::Start, Keys::Digits);
            assert!(app.arrive().is_empty());
            assert!(!app.split_active());
            assert!(app.frame(&f, &i).hits.iter().all(|hit| matches!(hit.action, Action::Type(_) | Action::LeaveAccess)));
            for action in [Action::Skip, Action::OpenData, Action::Back, Action::Open(Screen::Home)] {
                assert!(app.act(action, 0).is_empty());
            }
            app.key(Key::Power, 1);
            assert!(app.key(Key::VolumeDown, 2).is_empty());
            assert_eq!(app.screen(), Screen::Decrypt);
            assert_eq!(app.state.data, Data::Closed);
        }
    }

    #[test]
    fn only_one_redacted_answer_is_sent_and_sleep_clears_partial_input() {
        let (f, i) = (fonts(), info());
        let mut app = App::access(W, H, PPD, Prompt::Start, Keys::Digits);
        tap(&mut app, &f, &i, Action::Type(Cap::Char('8')));
        app.sleep(1);
        assert!(app.state.code.is_empty());
        app.wake(2);
        for ch in "0123".chars() {
            tap_at(&mut app, &f, &i, Action::Type(Cap::Char(ch)), 1000);
        }
        let effects = tap_at(&mut app, &f, &i, Action::Type(Cap::Enter), 1000);
        assert!(!format!("{effects:?}").contains("0123"));
        assert!(matches!(&effects[..], [Effect::Answer(a)] if a.0.as_str() == "0123"));
        assert!(app.act(Action::Type(Cap::Enter), 1001).is_empty());
        assert!(app.state.code.is_empty());
        assert_eq!(app.state.data, Data::Closed);
    }

    #[test]
    fn the_grid_leaves_room_for_cancel_and_observes_the_delay() {
        let (f, i) = (fonts(), info());
        let mut app = App::access(720, 1280, PPD, Prompt::Current, Keys::Pattern);
        app.held_off(30000, 0);
        assert!(app.frame(&f, &i).pattern.is_none());
        app.tick(30000);
        assert!(app.frame(&f, &i).pattern.is_some());
        assert_eq!(tap_at(&mut app, &f, &i, Action::LeaveAccess, 30001), vec![Effect::LeaveAccess]);
    }

    #[test]
    fn an_unreadable_lock_offers_only_power_off() {
        let (f, i) = (fonts(), info());
        let mut app = App::access(W, H, PPD, Prompt::Unreadable, Keys::Digits);
        assert!(matches!(&app.frame(&f, &i).hits[..], [hit] if hit.action == Action::LeaveAccess));
        assert!(app.act(Action::Back, 0).is_empty());
    }
}
