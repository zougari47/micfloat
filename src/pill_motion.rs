//! How the pill moves: it grows in, blends from one thing it shows to the
//! next, shakes at an error and shrinks away. Nothing here knows a clock, a
//! window or a drawing. Whoever shows a pill tells this what happened and
//! how much time has passed, and draws the `Pose` it gets back, which
//! `pill_look` can do. A pill that does not move smoothly goes through
//! here as well, and changes at once, as it did before it could move.

use std::f32::consts::TAU;
use std::time::Duration;

use crate::meter::{self, Bars, Level};

/// What the pill is told to show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Update {
    Listening,
    Transcribing,
    /// The text is where the user wanted it.
    Done,
    /// A few words that are not an error.
    Notice(&'static str),
    Failed(&'static str),
    Close,
}

/// What the pill is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// The mic is not open yet.
    Starting,
    Listening,
    /// The text is being made.
    Working,
    /// The text is where the user wanted it.
    Done,
    Notice(&'static str),
    Failed(&'static str),
}

/// What is in the pill.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Face {
    /// The bars, the wave or the dots.
    Meter,
    Words { words: &'static str, failed: bool },
    /// The sign that it worked.
    Check,
}

/// Where the sound that moves the bars comes from.
#[derive(Clone, Copy)]
pub enum Voice<'a> {
    Mic(&'a Level),
    /// A made-up voice, for showing the pill in the Settings.
    MadeUp,
}

/// How often a pill is drawn while its bars move.
pub const FRAME: Duration = Duration::from_millis(33);
/// While it changes from one thing to another, which is short.
pub const QUICK: Duration = Duration::from_millis(16);
/// While its bars only breathe, which is slow.
pub const CALM: Duration = Duration::from_millis(50);
/// A longer time than this between two frames counts as this: after a
/// pause the pill goes on from where it was, and skips nothing.
const LONGEST_STEP: Duration = Duration::from_millis(50);

/// How long the pill takes to grow in, in seconds.
const APPEAR: f32 = 0.22;
/// What it grows from: a small capsule, already a little solid, so that
/// the first frame shows something.
const SEED_WIDTH: f32 = 0.36;
const SEED_HEIGHT: f32 = 0.55;
const SEED_OPACITY: f32 = 0.3;
const SOLID_AFTER: f32 = 0.12;
/// How long it takes to shrink away, and to what.
const LEAVE: f32 = 0.15;
const LEFT_WIDTH: f32 = 0.45;
const LEFT_HEIGHT: f32 = 0.6;
/// An error shakes the pill sideways: for how long, how many times there
/// and back, and how far in pixels of the medium pill.
const SHAKE: f32 = 0.32;
const SWINGS: f32 = 2.5;
pub const SHAKE_REACH: f32 = 5.0;
/// One face takes the place of another: the old one is gone after
/// `TURN_OUT`, the new one comes from `TURN_IN` on, and at `TURN` it is over.
const TURN: f32 = 0.2;
const TURN_OUT: f32 = 0.11;
const TURN_IN: f32 = 0.05;
/// How far below its place a new face starts, and how far above its place
/// an old one ends, in pixels of the medium pill.
const RISE: f32 = 5.0;
const LIFT: f32 = 3.0;
/// How long the bars take to get the colour of an open mic, and to turn
/// from the voice to the wave that shows the text is made.
const GO_LIVE: f32 = 0.2;
const START_THINKING: f32 = 0.3;
/// The sign that it worked: when its mark starts, how long the mark takes
/// to be drawn and the ring to spread, and how long the sign is shown at
/// least before the pill may leave.
const MARK_FROM: f32 = 0.06;
const MARK_DRAWN: f32 = 0.2;
const RING_SPREAD: f32 = 0.34;
const DONE_SHOWN: f32 = 0.42;

/// How the pill looks at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// The width and the height of the pill, as parts of its full size. A
    /// little more than 1 for a moment while it springs in.
    pub width: f32,
    pub height: f32,
    /// How solid the pill and all that is in it are, from 0 to 1.
    pub opacity: f32,
    /// How far the pill is to the right of its place, in pixels of the
    /// medium pill.
    pub shift: f32,
    /// What is in the pill: first what goes, if anything does, then what
    /// is there or comes.
    pub faces: [Option<Shown>; 2],
    /// How far the bars are from the colour of a closed mic (0) to that of
    /// an open one (1).
    pub live: f32,
    /// How far they are from following the voice (0) to showing that the
    /// text is made (1).
    pub thinking: f32,
    /// How much of the check mark is drawn, from 0 to 1.
    pub mark: f32,
    /// How far the ring around the mark has spread, from 0 to 1, where it
    /// is gone.
    pub ring: f32,
}

/// One thing in the pill, at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub face: Face,
    pub opacity: f32,
    /// How far below its place it is, in pixels of the medium pill.
    pub drop: f32,
}

impl Pose {
    /// Whether the pill is in its place, in its full size.
    pub fn is_in_place(&self) -> bool {
        self.width == 1.0 && self.height == 1.0 && self.shift == 0.0
    }
}

/// A pill over time.
pub struct Motion {
    smooth: bool,
    stage: Stage,
    bars: Bars,
    /// The seconds since the pill appeared, and since its stage began.
    age: f32,
    in_stage: f32,
    live: f32,
    thinking: f32,
    /// The face that was there before, and the seconds since it began to
    /// make room.
    before: Option<(Face, f32)>,
    /// The seconds since an error began to shake the pill.
    shaking: Option<f32>,
    /// The seconds since the pill began to leave.
    leaving: Option<f32>,
    /// It was told to leave while the sign that it worked still plays.
    leaves_after_sign: bool,
    gone: bool,
}

impl Motion {
    /// A pill that has just appeared, with the mic not open yet.
    pub fn new(smooth: bool) -> Self {
        Self {
            smooth,
            stage: Stage::Starting,
            bars: Bars::default(),
            age: 0.0,
            in_stage: 0.0,
            live: 0.0,
            thinking: 0.0,
            before: None,
            shaking: None,
            leaving: None,
            leaves_after_sign: false,
            gone: false,
        }
    }

    pub fn update(&mut self, update: Update) {
        match update {
            Update::Listening => self.show(Stage::Listening),
            Update::Transcribing => self.show(Stage::Working),
            Update::Done => self.show(Stage::Done),
            Update::Notice(words) => self.show(Stage::Notice(words)),
            Update::Failed(words) => self.show(Stage::Failed(words)),
            Update::Close => self.leave(),
        }
    }

    pub fn show(&mut self, stage: Stage) {
        // A pill that leaves shows nothing new. One that does not move has
        // no sign that it worked: it is simply gone when it is closed.
        if self.leaving.is_some() || self.gone || (stage == Stage::Done && !self.smooth) {
            return;
        }
        let before = self.face();
        self.stage = stage;
        self.in_stage = 0.0;
        if self.smooth {
            if self.face() != before {
                self.before = Some((before, 0.0));
            }
            if matches!(stage, Stage::Failed(_)) {
                self.shaking = Some(0.0);
            }
        } else {
            (self.live, self.thinking) = self.aims();
        }
    }

    /// The pill goes away: at once, or by shrinking if it moves smoothly.
    /// The sign that it worked is shown to its end first.
    pub fn leave(&mut self) {
        if !self.smooth {
            self.gone = true;
        } else if self.stage == Stage::Done && self.in_stage < DONE_SHOWN {
            self.leaves_after_sign = true;
        } else if self.leaving.is_none() {
            self.leaving = Some(0.0);
        }
    }

    /// Lets the time since the last frame pass.
    pub fn advance(&mut self, elapsed: Duration, voice: Voice) {
        if self.gone {
            return;
        }
        let made_up = matches!(voice, Voice::MadeUp);
        let motion = match (self.smooth, self.stage) {
            (false, Stage::Listening) if made_up => meter::Motion::Demo,
            (false, Stage::Listening) => meter::Motion::Voice,
            (false, Stage::Working) => meter::Motion::Pulse,
            (true, Stage::Starting) => meter::Motion::Breath,
            (true, Stage::Listening) if made_up => meter::Motion::SoftDemo,
            (true, Stage::Listening) => meter::Motion::SoftVoice,
            (true, Stage::Working) => meter::Motion::Thought,
            _ => meter::Motion::Rest,
        };
        let silence = Level::default();
        let level = match voice {
            Voice::Mic(level) => level,
            Voice::MadeUp => &silence,
        };
        if !self.smooth {
            self.bars.advance(elapsed, motion, level);
            return;
        }
        let elapsed = elapsed.min(LONGEST_STEP);
        self.bars.advance(elapsed, motion, level);
        let dt = elapsed.as_secs_f32();
        self.age += dt;
        self.in_stage += dt;
        let (live, thinking) = self.aims();
        self.live = toward(self.live, live, dt / GO_LIVE);
        self.thinking = toward(self.thinking, thinking, dt / START_THINKING);
        self.before = self
            .before
            .map(|(face, since)| (face, since + dt))
            .filter(|(_, since)| *since < TURN);
        self.shaking = self
            .shaking
            .map(|since| since + dt)
            .filter(|since| *since < SHAKE);
        if self.leaves_after_sign && self.in_stage >= DONE_SHOWN {
            self.leaves_after_sign = false;
            self.leaving = Some(0.0);
        } else if let Some(since) = &mut self.leaving {
            *since += dt;
            self.gone = *since >= LEAVE;
        }
    }

    /// Whether the pill has left, and nothing of it is to be seen.
    pub fn is_gone(&self) -> bool {
        self.gone
    }

    pub fn is_smooth(&self) -> bool {
        self.smooth
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn bars(&self) -> &Bars {
        &self.bars
    }

    /// Whether a click on the bars ends the recording: only while there is
    /// one, in a pill that stays.
    pub fn takes_finish(&self) -> bool {
        self.stays() && matches!(self.stage, Stage::Starting | Stage::Listening)
    }

    /// Whether the pill is not on its way out.
    pub fn stays(&self) -> bool {
        self.leaving.is_none() && !self.gone
    }

    /// How long to wait before the pill is drawn again. Nothing if it does
    /// not move: then whatever happens next draws it.
    pub fn pause(&self) -> Option<Duration> {
        if self.gone {
            return None;
        }
        let words = matches!(self.stage, Stage::Notice(_) | Stage::Failed(_));
        if !self.smooth {
            return (!words).then_some(FRAME);
        }
        if self.is_changing() {
            return Some(QUICK);
        }
        match self.stage {
            Stage::Starting => Some(CALM),
            Stage::Listening if self.bars.is_calm() => Some(CALM),
            Stage::Listening | Stage::Working => Some(FRAME),
            Stage::Done | Stage::Notice(_) | Stage::Failed(_) => None,
        }
    }

    /// Whether the pill is between two of its looks, which wants more
    /// frames than bars that follow a voice.
    fn is_changing(&self) -> bool {
        self.age < APPEAR
            || self.leaving.is_some()
            || self.shaking.is_some()
            || self.before.is_some()
            || (self.live, self.thinking) != self.aims()
            || (self.stage == Stage::Done && self.in_stage < DONE_SHOWN)
    }

    /// Where `live` and `thinking` are heading in this stage.
    fn aims(&self) -> (f32, f32) {
        match self.stage {
            Stage::Starting => (0.0, 0.0),
            Stage::Working => (1.0, 1.0),
            // Bars that are not shown keep the colour they had.
            Stage::Listening => (1.0, 0.0),
            Stage::Done | Stage::Notice(_) | Stage::Failed(_) => (self.live, self.thinking),
        }
    }

    fn face(&self) -> Face {
        match self.stage {
            Stage::Starting | Stage::Listening | Stage::Working => Face::Meter,
            Stage::Done => Face::Check,
            Stage::Notice(words) => Face::Words {
                words,
                failed: false,
            },
            Stage::Failed(words) => Face::Words {
                words,
                failed: true,
            },
        }
    }

    /// How the pill looks now.
    pub fn pose(&self) -> Pose {
        let mut pose = Pose {
            width: 1.0,
            height: 1.0,
            opacity: 1.0,
            shift: 0.0,
            faces: [None, Some(Shown::whole(self.face()))],
            live: self.live,
            thinking: self.thinking,
            mark: 1.0,
            ring: 1.0,
        };
        if !self.smooth {
            return pose;
        }
        // What is in the pill fades with it, a little faster.
        let mut inside = 1.0;
        if self.age < APPEAR {
            let grown = spring(self.age);
            pose.width = SEED_WIDTH + (1.0 - SEED_WIDTH) * grown;
            pose.height = SEED_HEIGHT + (1.0 - SEED_HEIGHT) * grown;
            let solid = ease_out(self.age / SOLID_AFTER);
            pose.opacity = SEED_OPACITY + (1.0 - SEED_OPACITY) * solid;
            inside = smooth((self.age - 0.04) / (APPEAR - 0.08));
        }
        if let Some(since) = self.leaving {
            let left = (since / LEAVE).min(1.0);
            let shrunk = left * left;
            pose.width *= 1.0 - (1.0 - LEFT_WIDTH) * shrunk;
            pose.height *= 1.0 - (1.0 - LEFT_HEIGHT) * shrunk;
            pose.opacity *= 1.0 - smooth(left);
            inside *= 1.0 - smooth(left / 0.6);
        }
        if let Some(since) = self.shaking {
            let over = since / SHAKE;
            pose.shift = SHAKE_REACH * (TAU * SWINGS * over).sin() * (1.0 - over).powf(1.5);
        }
        if self.stage == Stage::Done {
            pose.mark = smooth((self.in_stage - MARK_FROM) / MARK_DRAWN);
            pose.ring = ((self.in_stage - MARK_FROM) / RING_SPREAD).clamp(0.0, 1.0);
        }
        let mut coming = Shown::whole(self.face());
        if let Some((face, since)) = self.before {
            let arrived = (since - TURN_IN) / (TURN - TURN_IN);
            coming.opacity = smooth(arrived);
            let out = since / TURN_OUT;
            let mut going = Shown::whole(face);
            going.opacity = 1.0 - smooth(out);
            // The bars stay where they are. Words and the sign slide.
            if coming.face != Face::Meter {
                coming.drop = RISE * (1.0 - ease_out(arrived));
            }
            if going.face != Face::Meter {
                going.drop = -LIFT * out.clamp(0.0, 1.0).powi(2);
            }
            going.opacity *= inside;
            pose.faces[0] = Some(going).filter(|going| going.opacity > 0.0);
        }
        coming.opacity *= inside;
        pose.faces[1] = Some(coming);
        pose
    }
}

impl Shown {
    /// A face in its place, with nothing taken from it.
    fn whole(face: Face) -> Self {
        Self {
            face,
            opacity: 1.0,
            drop: 0.0,
        }
    }
}

/// A value on its way to `aim`, one `step` nearer, and there at the end.
fn toward(value: f32, aim: f32, step: f32) -> f32 {
    if (aim - value).abs() <= step {
        aim
    } else {
        value + step.copysign(aim - value)
    }
}

/// From 0 to 1 while `at` goes from 0 to 1, slow at both ends.
fn smooth(at: f32) -> f32 {
    let at = at.clamp(0.0, 1.0);
    at * at * (3.0 - 2.0 * at)
}

/// The same, fast at first and slow at the end.
fn ease_out(at: f32) -> f32 {
    let left = 1.0 - at.clamp(0.0, 1.0);
    1.0 - left * left
}

/// Where a spring is that was let go at 0 and comes to rest at 1, after so
/// many seconds: it goes a little past 1 first, and is exactly at 1 from
/// `APPEAR` on.
fn spring(seconds: f32) -> f32 {
    const DAMPING: f32 = 0.62;
    const SPEED: f32 = 36.0;
    if seconds >= APPEAR {
        return 1.0;
    }
    let swing = SPEED * (1.0 - DAMPING * DAMPING).sqrt();
    let turn = swing * seconds;
    let away = (-DAMPING * SPEED * seconds).exp()
        * (turn.cos() + DAMPING * SPEED / swing * turn.sin());
    // The last of the swinging is taken out, so that the end is no jump.
    let settled = smooth((seconds - 0.6 * APPEAR) / (0.4 * APPEAR));
    1.0 - away * (1.0 - settled)
}

/// When the tour of the Settings opens the mic, makes the text and is done,
/// in seconds since the pill appeared, and how long it stays away.
const TOUR_LISTENS: f32 = 0.35;
const TOUR_WORKS: f32 = 4.6;
const TOUR_IS_DONE: f32 = 6.2;
const TOUR_AWAY: f32 = 0.9;

/// A pill that shows all it does, again and again, with a made-up voice:
/// for the Settings. A pill that does not move smoothly only listens there.
pub struct Tour {
    motion: Motion,
    /// The seconds since the pill appeared, and since it has gone.
    at: f32,
    away: f32,
}

impl Tour {
    pub fn new(smooth: bool) -> Self {
        let mut motion = Motion::new(smooth);
        if !smooth {
            motion.show(Stage::Listening);
        }
        Self {
            motion,
            at: 0.0,
            away: 0.0,
        }
    }

    pub fn motion(&self) -> &Motion {
        &self.motion
    }

    pub fn advance(&mut self, elapsed: Duration) {
        if !self.motion.is_smooth() {
            self.motion.advance(elapsed, Voice::MadeUp);
            return;
        }
        let dt = elapsed.min(LONGEST_STEP).as_secs_f32();
        if self.motion.is_gone() {
            self.away += dt;
            if self.away >= TOUR_AWAY {
                *self = Self::new(true);
            }
            return;
        }
        let before = self.at;
        self.at += dt;
        let reached = |moment: f32| before < moment && self.at >= moment;
        if reached(TOUR_LISTENS) {
            self.motion.show(Stage::Listening);
        }
        if reached(TOUR_WORKS) {
            self.motion.show(Stage::Working);
        }
        if reached(TOUR_IS_DONE) {
            self.motion.show(Stage::Done);
            self.motion.leave();
        }
        self.motion.advance(elapsed, Voice::MadeUp);
    }

    /// How long to wait before the next frame. The tour never stands still.
    pub fn pause(&self) -> Duration {
        self.motion.pause().unwrap_or(CALM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(16);

    /// Lets time pass in frames of 16 ms, and returns the pose after each.
    fn play(motion: &mut Motion, seconds: f32) -> Vec<Pose> {
        let frames = (seconds / TICK.as_secs_f32()).round() as usize;
        (0..frames)
            .map(|_| {
                motion.advance(TICK, Voice::MadeUp);
                motion.pose()
            })
            .collect()
    }

    /// A pill that has grown in and listens.
    fn listening() -> Motion {
        let mut motion = Motion::new(true);
        motion.update(Update::Listening);
        play(&mut motion, 0.5);
        motion
    }

    fn face(pose: &Pose) -> Face {
        pose.faces[1].unwrap().face
    }

    /// The biggest change from one frame to the next of what `part` reads.
    fn biggest_step(poses: &[Pose], part: impl Fn(&Pose) -> f32) -> f32 {
        poses
            .windows(2)
            .map(|pair| (part(&pair[1]) - part(&pair[0])).abs())
            .fold(0.0, f32::max)
    }

    const AT_REST: Pose = Pose {
        width: 1.0,
        height: 1.0,
        opacity: 1.0,
        shift: 0.0,
        faces: [
            None,
            Some(Shown {
                face: Face::Meter,
                opacity: 1.0,
                drop: 0.0,
            }),
        ],
        live: 1.0,
        thinking: 0.0,
        mark: 1.0,
        ring: 1.0,
    };

    #[test]
    fn a_pill_that_does_not_move_changes_at_once_as_before() {
        let mut motion = Motion::new(false);
        let starting = Pose {
            live: 0.0,
            ..AT_REST
        };
        assert_eq!(motion.pose(), starting);
        assert!(motion.takes_finish());
        // Drawn every 33 ms, whatever it shows, but not for words.
        assert_eq!(motion.pause(), Some(FRAME));
        motion.update(Update::Listening);
        assert_eq!(motion.pose(), AT_REST);
        assert_eq!(motion.pause(), Some(FRAME));
        motion.update(Update::Transcribing);
        assert_eq!(motion.stage(), Stage::Working);
        assert!(!motion.takes_finish());
        assert_eq!(motion.pause(), Some(FRAME));
        // It has no sign that it worked.
        motion.update(Update::Done);
        assert_eq!(motion.stage(), Stage::Working);
        motion.update(Update::Notice("Copied"));
        assert_eq!(
            face(&motion.pose()),
            Face::Words {
                words: "Copied",
                failed: false
            }
        );
        assert!(motion.pose().is_in_place() && motion.pose().faces[0].is_none());
        assert_eq!(motion.pause(), None);
        motion.update(Update::Failed("No microphone"));
        assert!(motion.pose().is_in_place());
        assert_eq!(motion.pause(), None);
        // However much time passes, nothing but the bars moves.
        motion.advance(Duration::from_secs(3), Voice::MadeUp);
        assert!(motion.pose().is_in_place());
        assert!(!motion.is_gone());
        motion.update(Update::Close);
        assert!(motion.is_gone());
        assert_eq!(motion.pause(), None);
    }

    #[test]
    fn the_plain_bars_get_the_time_and_the_motion_they_always_got() {
        let level = Level::default();
        level.set_from(&[0.2; 160]);
        let mut motion = Motion::new(false);
        let mut bars = Bars::default();
        let steps = [
            (None, meter::Motion::Rest),
            (Some(Update::Listening), meter::Motion::Voice),
            (Some(Update::Transcribing), meter::Motion::Pulse),
            (Some(Update::Notice("Copied")), meter::Motion::Rest),
        ];
        for (update, plain) in steps {
            if let Some(update) = update {
                motion.update(update);
            }
            // Also a long wait, which is not cut short for this pill.
            for millis in [33, 33, 70, 33] {
                let elapsed = Duration::from_millis(millis);
                motion.advance(elapsed, Voice::Mic(&level));
                bars.advance(elapsed, plain, &level);
                assert_eq!(motion.bars().heights(), bars.heights());
            }
        }
    }

    #[test]
    fn the_pill_grows_in_with_a_spring_in_about_a_fifth_of_a_second() {
        let mut motion = Motion::new(true);
        // The first frame, before any time has passed: small, and to be seen.
        motion.advance(Duration::ZERO, Voice::MadeUp);
        let first = motion.pose();
        assert!(first.width < 0.4 && first.height < 0.6);
        assert!(first.opacity >= 0.25 && first.opacity < 0.5);
        assert!(motion.pause() == Some(QUICK));

        let poses = play(&mut motion, 0.4);
        let widest = poses.iter().map(|pose| pose.width).fold(0.0, f32::max);
        let highest = poses.iter().map(|pose| pose.height).fold(0.0, f32::max);
        // A slight overshoot, and none that could be called a bounce.
        assert!(widest > 1.01 && widest < 1.07, "{widest}");
        assert!(highest > 1.0 && highest < 1.05, "{highest}");
        // It gets more solid all the way, and is solid before it is full size.
        assert!(poses.windows(2).all(|pair| pair[1].opacity >= pair[0].opacity));
        // In place from about 200 ms on, and exactly so.
        let settled = poses.iter().position(Pose::is_in_place).unwrap();
        let seconds = (settled + 1) as f32 * TICK.as_secs_f32();
        assert!((0.15..=0.25).contains(&seconds), "{seconds}");
        assert!(poses[settled..].iter().all(|pose| pose.is_in_place() && pose.opacity == 1.0));
        // No jump on the way, not even where the spring is put to rest.
        assert!(biggest_step(&poses, |pose| pose.width) < 0.2);
        assert!(biggest_step(&poses[4..], |pose| pose.width) < 0.06);
        // The mic is not open: the bars wait in their place and breathe.
        assert_eq!(face(&poses[20]), Face::Meter);
        assert_eq!(poses[20].live, 0.0);
        assert_eq!(motion.pause(), Some(CALM));
    }

    #[test]
    fn the_spring_starts_at_nothing_and_rests_exactly_at_the_end() {
        assert_eq!(spring(0.0), 0.0);
        assert_eq!(spring(APPEAR), 1.0);
        assert_eq!(spring(10.0), 1.0);
        let just_before = spring(APPEAR - 0.001);
        assert!((just_before - 1.0).abs() < 0.001, "{just_before}");
        let peak = (0..220)
            .map(|millis| spring(millis as f32 / 1000.0))
            .fold(0.0, f32::max);
        assert!(peak > 1.03 && peak < 1.1, "{peak}");
    }

    #[test]
    fn the_bars_take_the_colour_of_an_open_mic_without_a_cut() {
        let mut motion = Motion::new(true);
        play(&mut motion, 0.3);
        motion.update(Update::Listening);
        assert_eq!(motion.pose().live, 0.0);
        let poses = play(&mut motion, 0.4);
        assert!(biggest_step(&poses, |pose| pose.live) < 0.1);
        assert_eq!(poses.last().unwrap().live, 1.0);
        // The same face all along: nothing fades out or in.
        assert!(poses.iter().all(|pose| pose.faces[0].is_none()));
        assert!(poses.iter().all(|pose| pose.faces[1] == AT_REST.faces[1]));
    }

    #[test]
    fn listening_melts_into_working() {
        let mut motion = listening();
        assert_eq!(motion.pose(), AT_REST);
        let before = *motion.bars().heights();
        motion.update(Update::Transcribing);
        // At the moment of the change the pill looks as it did.
        assert_eq!(motion.pose(), AT_REST);
        assert!(!motion.takes_finish());
        assert_eq!(motion.pause(), Some(QUICK));
        let poses = play(&mut motion, 0.5);
        assert!(biggest_step(&poses, |pose| pose.thinking) < 0.07);
        assert_eq!(poses.last().unwrap().thinking, 1.0);
        assert!(poses.iter().all(|pose| pose.is_in_place() && pose.faces[0].is_none()));
        // The bars go on from where the voice left them.
        let mut again = listening();
        again.update(Update::Transcribing);
        again.advance(TICK, Voice::MadeUp);
        let after = again.bars().heights();
        assert!((0..meter::BARS).all(|bar| (after[bar] - before[bar]).abs() < 0.1));
        // Once the change is over, the usual number of frames is enough.
        assert_eq!(motion.pause(), Some(FRAME));
    }

    #[test]
    fn words_fade_and_slide_in_while_the_bars_fade_out() {
        let mut motion = listening();
        motion.update(Update::Notice("Copied"));
        let copied = Face::Words {
            words: "Copied",
            failed: false,
        };
        let poses = play(&mut motion, 0.3);
        // Both are there for a moment: the bars go, the words come.
        let both: Vec<&Pose> = poses.iter().filter(|pose| pose.faces[0].is_some()).collect();
        assert!(both.len() >= 4, "{}", both.len());
        assert!(both.iter().all(|pose| pose.faces[0].unwrap().face == Face::Meter));
        assert!(poses.iter().all(|pose| face(pose) == copied));
        let going = |pose: &Pose| pose.faces[0].map_or(0.0, |shown| shown.opacity);
        let coming = |pose: &Pose| pose.faces[1].unwrap().opacity;
        let drop = |pose: &Pose| pose.faces[1].unwrap().drop;
        assert!(poses.windows(2).all(|pair| going(&pair[1]) <= going(&pair[0])));
        assert!(poses.windows(2).all(|pair| coming(&pair[1]) >= coming(&pair[0])));
        assert!(poses.windows(2).all(|pair| drop(&pair[1]) <= drop(&pair[0])));
        assert!(biggest_step(&poses, coming) < 0.35 && biggest_step(&poses, going) < 0.45);
        // The words start low and unseen, and end in their place.
        assert!(coming(&poses[0]) == 0.0 && drop(&poses[0]) > 3.0);
        let last = poses.last().unwrap();
        assert_eq!(last.faces, [None, Some(Shown::whole(copied))]);
        assert!(last.is_in_place());
        // Words that are there do not move: nothing more is drawn.
        assert_eq!(motion.pause(), None);

        // Other words take their place in the same way.
        motion.update(Update::Notice("Allow pasting?"));
        let poses = play(&mut motion, 0.3);
        assert_eq!(poses[2].faces[0].unwrap().face, copied);
        assert!(poses[2].faces[0].unwrap().drop < 0.0);
        assert_eq!(motion.pause(), None);
        // The same words again change nothing.
        motion.update(Update::Notice("Allow pasting?"));
        assert_eq!(motion.pause(), None);
    }

    #[test]
    fn an_error_shakes_the_pill_two_or_three_times_and_puts_it_back() {
        let mut motion = listening();
        motion.update(Update::Failed("No microphone"));
        let poses = play(&mut motion, 0.5);
        let shifts: Vec<f32> = poses.iter().map(|pose| pose.shift).collect();
        let (left, right) = shifts
            .iter()
            .fold((0.0f32, 0.0f32), |(left, right), x| (left.min(*x), right.max(*x)));
        assert!(right > 2.0 && right <= SHAKE_REACH, "{right}");
        assert!(left < -1.5 && left >= -SHAKE_REACH, "{left}");
        // Each swing is a change of side.
        let sides: Vec<bool> = shifts.iter().filter(|x| x.abs() > 0.3).map(|x| *x > 0.0).collect();
        let swings = 1 + sides.windows(2).filter(|pair| pair[0] != pair[1]).count();
        assert!((4..=6).contains(&swings), "{swings} half swings");
        // Over after about 300 ms, and then exactly in place.
        let still = shifts.iter().rposition(|x| *x != 0.0).unwrap() + 1;
        let seconds = still as f32 * TICK.as_secs_f32();
        assert!((0.25..=0.35).contains(&seconds), "{seconds}");
        assert!(poses.last().unwrap().is_in_place());
        // Only sideways.
        assert!(poses.iter().all(|pose| pose.width == 1.0 && pose.height == 1.0));
        // The message comes with it.
        let words = Face::Words {
            words: "No microphone",
            failed: true,
        };
        assert!(poses.iter().all(|pose| face(pose) == words));
        assert_eq!(motion.pause(), None);
    }

    #[test]
    fn the_sign_that_it_worked_is_drawn_and_then_the_pill_shrinks_away() {
        let mut motion = listening();
        motion.update(Update::Transcribing);
        play(&mut motion, 0.6);
        // As a dictation ends: done, and closed right after.
        motion.update(Update::Done);
        motion.update(Update::Close);
        assert!(!motion.is_gone());
        let mut poses = Vec::new();
        while !motion.is_gone() {
            poses.extend(play(&mut motion, 0.016));
            assert!(poses.len() < 100, "the pill never left");
        }
        let seconds = poses.len() as f32 * TICK.as_secs_f32();
        // The sign for about 0.4 s, then about 0.15 s to leave.
        assert!((0.5..=0.65).contains(&seconds), "{seconds}");

        let leaves = poses.iter().position(|pose| !pose.is_in_place()).unwrap();
        let sign = &poses[..leaves];
        // The mark is drawn from nothing to all of it, without a jump, and
        // then stays for a moment.
        assert!(sign.iter().all(|pose| face(pose) == Face::Check));
        assert_eq!(sign[0].mark, 0.0);
        assert!(sign.windows(2).all(|pair| pair[1].mark >= pair[0].mark));
        assert!(biggest_step(sign, |pose| pose.mark) < 0.2);
        let drawn = sign.iter().position(|pose| pose.mark == 1.0).unwrap();
        assert!(leaves - drawn >= 6, "the whole mark for {} frames", leaves - drawn);
        assert!(sign.windows(2).all(|pair| pair[1].ring >= pair[0].ring));
        assert_eq!(sign.last().unwrap().ring, 1.0);

        // Then it only gets smaller and fainter, to nothing.
        let leaving = &poses[leaves..];
        let seconds = leaving.len() as f32 * TICK.as_secs_f32();
        assert!((0.12..=0.18).contains(&seconds), "{seconds}");
        for pair in leaving.windows(2) {
            assert!(pair[1].width < pair[0].width && pair[1].height < pair[0].height);
            assert!(pair[1].opacity <= pair[0].opacity);
        }
        let last = leaving.last().unwrap();
        assert!(last.opacity == 0.0 && last.width < 0.5 && last.height < 0.65);
        assert!(leaving.iter().all(|pose| pose.width <= 1.0 && pose.shift == 0.0));
        assert_eq!(motion.pause(), None);

        // What comes after it has left changes nothing.
        motion.update(Update::Listening);
        motion.advance(TICK, Voice::MadeUp);
        assert!(motion.is_gone() && motion.pose() == *last);
    }

    #[test]
    fn a_sign_that_was_shown_long_enough_does_not_hold_the_pill() {
        let mut motion = listening();
        motion.update(Update::Done);
        play(&mut motion, 1.0);
        assert_eq!(motion.pause(), None);
        motion.update(Update::Close);
        assert_eq!(motion.pause(), Some(QUICK));
        let poses = play(&mut motion, 0.2);
        assert!(!poses[0].is_in_place());
        assert!(motion.is_gone());
    }

    #[test]
    fn a_pill_that_leaves_takes_no_clicks_and_shows_nothing_new() {
        let mut motion = listening();
        assert!(motion.takes_finish() && motion.stays());
        motion.update(Update::Close);
        assert!(!motion.takes_finish() && !motion.stays());
        play(&mut motion, 0.05);
        let pose = motion.pose();
        motion.update(Update::Failed("Could not copy"));
        motion.update(Update::Close);
        assert_eq!(motion.pose(), pose);
        assert_eq!(face(&pose), Face::Meter);
        // Leaving again does not start it over.
        play(&mut motion, 0.12);
        assert!(motion.is_gone());
    }

    #[test]
    fn a_pill_can_leave_while_it_still_grows_in() {
        let mut motion = Motion::new(true);
        play(&mut motion, 0.05);
        motion.update(Update::Close);
        let poses = play(&mut motion, 0.2);
        assert!(motion.is_gone());
        assert!(poses.windows(2).all(|pair| pair[1].opacity <= pair[0].opacity));
        assert!(poses.iter().all(|pose| pose.width < 1.07));
    }

    #[test]
    fn a_long_wait_between_two_frames_skips_nothing() {
        // The first frames of a program that is still starting can be far apart.
        let mut motion = Motion::new(true);
        motion.advance(Duration::ZERO, Voice::MadeUp);
        motion.advance(Duration::from_secs(2), Voice::MadeUp);
        let pose = motion.pose();
        assert!(pose.width < 0.9, "{}", pose.width);
        // Words that have been there for a while and then leave.
        let mut motion = listening();
        motion.update(Update::Notice("Copied"));
        play(&mut motion, 0.3);
        motion.update(Update::Close);
        motion.advance(Duration::from_millis(1500), Voice::MadeUp);
        assert!(!motion.is_gone());
        assert!(motion.pose().opacity > 0.5);
    }

    #[test]
    fn more_frames_are_drawn_only_while_the_pill_changes() {
        let level = Level::default();
        let mut motion = Motion::new(true);
        let mut quick = 0;
        let mut frames = 0;
        let mut step = |motion: &mut Motion, seconds: f32, level: &Level| {
            let mut left = seconds;
            while left > 0.0 {
                let pause = motion.pause().unwrap();
                motion.advance(pause, Voice::Mic(level));
                left -= pause.as_secs_f32();
                frames += 1;
                quick += usize::from(pause == QUICK);
            }
        };
        step(&mut motion, 0.3, &level);
        motion.update(Update::Listening);
        // Ten seconds of silence, then two of a voice.
        step(&mut motion, 10.0, &level);
        assert_eq!(motion.pause(), Some(CALM));
        level.set_from(&[0.3; 160]);
        step(&mut motion, 2.0, &level);
        assert_eq!(motion.pause(), Some(FRAME));
        // Fewer frames than a pill that is always drawn every 33 ms, and
        // the quick ones only while it grew in and the mic went live.
        assert!(frames < (12.3 / FRAME.as_secs_f32()) as usize, "{frames}");
        assert!(quick <= 30, "{quick}");
    }

    #[test]
    fn the_tour_of_the_settings_shows_everything_and_starts_over() {
        let mut tour = Tour::new(true);
        let mut seen = Vec::new();
        let mut rounds = 0;
        let mut was_gone = false;
        let mut seconds = 0.0;
        while rounds < 2 {
            let pause = tour.pause();
            tour.advance(pause);
            seconds += pause.as_secs_f32();
            let stage = tour.motion().stage();
            if seen.last() != Some(&stage) {
                seen.push(stage);
            }
            let gone = tour.motion().is_gone();
            rounds += usize::from(was_gone && !gone);
            was_gone = gone;
            assert!(seconds < 30.0, "the tour does not come round");
        }
        let round = [
            Stage::Starting,
            Stage::Listening,
            Stage::Working,
            Stage::Done,
        ];
        assert_eq!(seen[..4], round);
        assert_eq!(seen[4..8], round);
        // One round takes a few seconds: long enough to see, short enough
        // to wait for.
        assert!((12.0..=20.0).contains(&seconds), "{seconds}");

        // Without the motion the pill only listens, and never leaves.
        let mut plain = Tour::new(false);
        for _ in 0..400 {
            plain.advance(Duration::from_millis(50));
        }
        assert_eq!(plain.motion().stage(), Stage::Listening);
        assert!(!plain.motion().is_gone() && plain.motion().pose().is_in_place());
        assert_eq!(plain.pause(), FRAME);
    }
}
