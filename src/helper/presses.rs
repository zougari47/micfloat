//! What a press and a release of the key mean. There are no clocks, files or
//! processes here: the helper tells what happened and when, and does what
//! comes out.

use std::time::{Duration, Instant};

use crate::settings::ShortcutMode;

/// In `HoldOrTap`, a press that is shorter than this is a tap. A tap lasts
/// about 0.1 to 0.25 seconds, and nobody says a word in less than this.
pub const HOLD: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// The key went down.
    Down,
    /// The key went up. The mode is what the Settings say now.
    Up(ShortcutMode),
    /// The dictation is over, however it ended.
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Start a dictation, as a launch of the program does: if one runs
    /// already, however it was started, that one is finished instead, and
    /// `Ended` has to follow.
    Start,
    /// Tell the dictation that the user is done talking.
    Finish,
}

/// A key that is held down may be told again and again, as a typed letter
/// repeats. No desktop waits this long between two of those, so a press this
/// long after the last one is a new press, whose release got lost.
const NEW_PRESS: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
pub struct Presses {
    state: State,
    /// When the key last went down, or was told again as down.
    last_down: Option<Instant>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum State {
    /// The key is up and no dictation of ours takes in speech.
    #[default]
    Idle,
    /// The key is down, and this press started the dictation that runs.
    Held { since: Instant },
    /// A dictation runs with the key up. The next press finishes it.
    Running,
    /// The key is down and its release means nothing: the press finished a
    /// dictation, or the dictation ended while the key was held.
    Spent,
}

impl Presses {
    /// Takes what happened at `now`, and tells what to do about it.
    pub fn handle(&mut self, event: Event, now: Instant) -> Option<Action> {
        if event == Event::Down {
            let last = self.last_down.replace(now);
            if last.is_some_and(|last| now.saturating_duration_since(last) >= NEW_PRESS) {
                self.forget_the_key();
            }
        }
        let (state, action) = match (self.state, event) {
            (State::Idle, Event::Down) => (State::Held { since: now }, Some(Action::Start)),
            (State::Running, Event::Down) => (State::Spent, Some(Action::Finish)),
            // The desktop repeats a key that is held down.
            (state @ (State::Held { .. } | State::Spent), Event::Down) => (state, None),

            (State::Held { since }, Event::Up(mode)) => {
                let finish = match mode {
                    ShortcutMode::Hold => true,
                    ShortcutMode::Tap => false,
                    ShortcutMode::HoldOrTap => now.saturating_duration_since(since) >= HOLD,
                };
                if finish {
                    (State::Idle, Some(Action::Finish))
                } else {
                    (State::Running, None)
                }
            }
            (State::Spent, Event::Up(_)) => (State::Idle, None),
            // A release with no press before it, which the desktop sends
            // when the helper starts while the key is down.
            (state @ (State::Idle | State::Running), Event::Up(_)) => (state, None),

            (State::Held { .. }, Event::Ended) => (State::Spent, None),
            (State::Running, Event::Ended) => (State::Idle, None),
            (state @ (State::Idle | State::Spent), Event::Ended) => (state, None),
        };
        self.state = state;
        action
    }

    /// Nobody knows whether the key is still down: the desktop stopped
    /// telling about it, or a release got lost. Counts it as up, and keeps a
    /// running dictation: the next press finishes it.
    pub fn forget_the_key(&mut self) {
        self.state = match self.state {
            State::Held { .. } => State::Running,
            State::Spent => State::Idle,
            state => state,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::Action::{Finish, Start};
    use super::Event::{Down, Ended, Up};
    use super::*;
    use crate::settings::ShortcutMode::{Hold, HoldOrTap, Tap};

    /// Feeds in events, each with the milliseconds since the start, and
    /// returns what came out of each.
    fn run(events: &[(u64, Event)]) -> Vec<Option<Action>> {
        let start = Instant::now();
        let mut presses = Presses::default();
        events
            .iter()
            .map(|(at, event)| presses.handle(*event, start + Duration::from_millis(*at)))
            .collect()
    }

    const LONG: u64 = 3000;
    const SHORT: u64 = 120;

    #[test]
    fn holding_dictates_until_the_release() {
        for mode in [Hold, HoldOrTap] {
            let actions = run(&[(0, Down), (LONG, Up(mode)), (5000, Down), (9000, Up(mode))]);
            assert_eq!(
                actions,
                [Some(Start), Some(Finish), Some(Start), Some(Finish)]
            );
        }
    }

    #[test]
    fn a_tap_starts_and_the_next_press_finishes() {
        for mode in [Tap, HoldOrTap] {
            let actions = run(&[
                (0, Down),
                (SHORT, Up(mode)),
                (4000, Down),
                (4000 + SHORT, Up(mode)),
                (9000, Down),
            ]);
            assert_eq!(
                actions,
                [Some(Start), None, Some(Finish), None, Some(Start)]
            );
        }
    }

    #[test]
    fn in_tap_mode_a_long_press_is_a_tap_too() {
        let actions = run(&[(0, Down), (LONG, Up(Tap)), (6000, Down), (9000, Up(Tap))]);
        assert_eq!(actions, [Some(Start), None, Some(Finish), None]);
    }

    #[test]
    fn in_hold_mode_even_a_short_press_ends_at_the_release() {
        let actions = run(&[(0, Down), (30, Up(Hold)), (60, Down), (90, Up(Hold))]);
        assert_eq!(
            actions,
            [Some(Start), Some(Finish), Some(Start), Some(Finish)]
        );
    }

    #[test]
    fn hold_or_tap_tells_them_apart_by_the_time() {
        let hold = HOLD.as_millis() as u64;
        assert_eq!(
            run(&[(0, Down), (hold - 1, Up(HoldOrTap))]),
            [Some(Start), None]
        );
        assert_eq!(
            run(&[(0, Down), (hold, Up(HoldOrTap))]),
            [Some(Start), Some(Finish)]
        );
    }

    #[test]
    fn a_long_press_after_a_tap_finishes_at_once_and_its_release_means_nothing() {
        let actions = run(&[
            (0, Down),
            (SHORT, Up(HoldOrTap)),
            (2000, Down),
            (2000 + LONG, Up(HoldOrTap)),
        ]);
        assert_eq!(actions, [Some(Start), None, Some(Finish), None]);
    }

    #[test]
    fn a_quick_double_press_starts_and_finishes_one_dictation() {
        let actions = run(&[
            (0, Down),
            (80, Up(HoldOrTap)),
            (160, Down),
            (240, Up(HoldOrTap)),
            (320, Down),
        ]);
        assert_eq!(
            actions,
            [Some(Start), None, Some(Finish), None, Some(Start)]
        );
    }

    #[test]
    fn a_repeating_key_is_one_press() {
        for mode in [Hold, HoldOrTap, Tap] {
            let actions = run(&[
                (0, Down),
                (600, Down),
                (640, Down),
                (680, Down),
                (LONG, Up(mode)),
            ]);
            assert_eq!(actions[..4], [Some(Start), None, None, None], "{mode:?}");
            // It repeats as well while it finishes a dictation.
            let actions = run(&[
                (0, Down),
                (SHORT, Up(Tap)),
                (2000, Down),
                (2600, Down),
                (2640, Down),
                (3000, Up(mode)),
                (5000, Down),
            ]);
            let expected = [
                Some(Start),
                None,
                Some(Finish),
                None,
                None,
                None,
                Some(Start),
            ];
            assert_eq!(actions, expected, "{mode:?}");
        }
    }

    #[test]
    fn a_lost_release_does_not_make_the_key_deaf() {
        let late = NEW_PRESS.as_millis() as u64;
        for mode in [Hold, HoldOrTap, Tap] {
            // The release of the first press never came. The second press
            // finishes the dictation, as a press does while one runs.
            let actions = run(&[
                (0, Down),
                (late, Down),
                (late + SHORT, Up(mode)),
                (3 * late, Down),
            ]);
            assert_eq!(
                actions,
                [Some(Start), Some(Finish), None, Some(Start)],
                "{mode:?}"
            );
        }
        // The release of a press that finished got lost.
        let actions = run(&[
            (0, Down),
            (SHORT, Up(Tap)),
            (1000, Down),
            (1000 + late, Down),
        ]);
        assert_eq!(actions, [Some(Start), None, Some(Finish), Some(Start)]);
        // A key that repeats for a long time is still one press.
        let mut events = vec![(0, Down)];
        events.extend((1..400).map(|repeat| (500 + repeat * 40, Down)));
        let actions = run(&events);
        assert_eq!(actions[0], Some(Start));
        assert!(actions[1..].iter().all(Option::is_none));
    }

    #[test]
    fn a_dictation_that_ends_while_the_key_is_held_is_not_finished_or_started_again() {
        for mode in [Hold, HoldOrTap, Tap] {
            let actions = run(&[
                (0, Down),
                (2000, Ended),
                (2600, Down),
                (LONG, Up(mode)),
                (5000, Down),
            ]);
            assert_eq!(
                actions,
                [Some(Start), None, None, None, Some(Start)],
                "{mode:?}"
            );
        }
    }

    #[test]
    fn after_a_dictation_that_ended_by_itself_the_next_press_starts_one() {
        // The user closed the pill, or it reached its longest length.
        let actions = run(&[(0, Down), (SHORT, Up(Tap)), (4000, Ended), (6000, Down)]);
        assert_eq!(actions, [Some(Start), None, None, Some(Start)]);
        // Finished by the release: the end that follows changes nothing.
        let actions = run(&[(0, Down), (LONG, Up(Hold)), (4000, Ended), (6000, Down)]);
        assert_eq!(actions, [Some(Start), Some(Finish), None, Some(Start)]);
    }

    #[test]
    fn a_press_that_met_a_running_dictation_only_finished_it() {
        // `Start` found a dictation that was started in another way, and
        // told it to finish, so `Ended` follows at once.
        for mode in [Hold, HoldOrTap, Tap] {
            let actions = run(&[(0, Down), (0, Ended), (LONG, Up(mode)), (5000, Down)]);
            assert_eq!(actions, [Some(Start), None, None, Some(Start)], "{mode:?}");
        }
    }

    #[test]
    fn the_mode_is_the_one_at_the_release() {
        let actions = run(&[(0, Down), (LONG, Up(Tap)), (5000, Down), (5050, Up(Hold))]);
        assert_eq!(actions, [Some(Start), None, Some(Finish), None]);
    }

    #[test]
    fn a_release_without_a_press_means_nothing() {
        assert_eq!(
            run(&[(0, Up(Hold)), (10, Ended), (20, Down)]),
            [None, None, Some(Start)]
        );
    }

    #[test]
    fn a_forgotten_key_counts_as_up() {
        let start = Instant::now();
        let mut presses = Presses::default();
        assert_eq!(presses.handle(Down, start), Some(Start));
        // The release never came. The dictation keeps running.
        presses.forget_the_key();
        assert_eq!(presses.handle(Down, start + HOLD), Some(Finish));
        presses.forget_the_key();
        assert_eq!(presses.handle(Down, start + 2 * HOLD), Some(Start));
    }
}
