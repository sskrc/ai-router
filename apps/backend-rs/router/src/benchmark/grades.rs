//! The grades A to D a measurement is given, and where they come from: one
//! place for every threshold (benchmarks-2026-11-16.md, J4 of
//! admin-redesign-benchmark-multimodel-2026-11-16.md).
//!
//! A grade is a hint for the screen, never a pass mark: nothing in the router
//! reads it to choose a row, and a row that is slow is still a row (the old
//! benchmark's four steps were the same, benchmark-criteria-2026-11-15.md 2.2).
//!
//! | Kind | Measured | A | B | C | D |
//! | --- | --- | --- | --- | --- | --- |
//! | LLM | tokens per second (higher is better) | 100 or more | 50 or more | 30 or more | below 30 |
//! | embedding | one sentence, ms | 30 or less | 70 or less | 160 or less | over 160 |
//! | OCR (`yomitoku`) | one picture, ms | 4000 or less | 7000 or less | 10000 or less | over 10000 |
//! | faces (`face`) | one picture, ms | 300 or less | 600 or less | 900 or less | over 900 |
//! | CLIP (`clip`) | eight queries in one request, ms | 150 or less | 400 or less | 1000 or less | over 1000 |
//! | transcription (`whisper`) | seconds of sound per second of work (higher is better) | 2.19 or more | 1.10 or more | 0.365 or more | below 0.365 |
//!
//! Not graded: speech, separation, and every generation (image, music, video,
//! 3D). Their time depends on what was asked for as much as on the engine, and
//! the old screen did not grade them either.
//!
//! The first five are the old screen's steps as they were (the old screen's
//! numbers had no record of which machine they were taken from, so they are
//! kept, not re-derived). Whisper's were seconds for a sample of 32.879 seconds
//! (`WHISPER_OLD_SAMPLE_SECONDS`), 15, 30 and 90; the sample here is another
//! one (the router makes its own, [`super::samples`]), so the steps are
//! converted to a ratio of the sound's length to the time it took, which does
//! not depend on the sample: 32.879 / 15 = 2.19, / 30 = 1.10, / 90 = 0.365.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Grade {
    A,
    B,
    C,
    D,
}

/// Which way a better value goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Better {
    Higher,
    Lower,
}

/// Three limits, from the best step to the worst, and which way is better.
/// A value on a limit is in the better step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scale {
    pub better: Better,
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

impl Scale {
    pub fn grade(&self, value: f64) -> Grade {
        let within = |limit: f64| match self.better {
            Better::Higher => value >= limit,
            Better::Lower => value <= limit,
        };
        if within(self.a) {
            Grade::A
        } else if within(self.b) {
            Grade::B
        } else if within(self.c) {
            Grade::C
        } else {
            Grade::D
        }
    }
}

/// How long the sample of the old transcription steps was, in seconds.
const WHISPER_OLD_SAMPLE_SECONDS: f64 = 32.879;

/// Tokens per second.
pub const LLM: Scale = Scale { better: Better::Higher, a: 100.0, b: 50.0, c: 30.0 };
/// Milliseconds for one sentence.
pub const EMBEDDING: Scale = Scale { better: Better::Lower, a: 30.0, b: 70.0, c: 160.0 };
/// Milliseconds for one picture.
pub const OCR: Scale = Scale { better: Better::Lower, a: 4_000.0, b: 7_000.0, c: 10_000.0 };
/// Milliseconds for one picture.
pub const FACES: Scale = Scale { better: Better::Lower, a: 300.0, b: 600.0, c: 900.0 };
/// Milliseconds for eight queries sent as one request.
pub const CLIP: Scale = Scale { better: Better::Lower, a: 150.0, b: 400.0, c: 1_000.0 };
/// Seconds of sound per second of work: the old steps of 15, 30 and 90 seconds for a sample of
/// [`WHISPER_OLD_SAMPLE_SECONDS`], as ratios.
pub const WHISPER: Scale =
    Scale { better: Better::Higher, a: WHISPER_OLD_SAMPLE_SECONDS / 15.0, b: WHISPER_OLD_SAMPLE_SECONDS / 30.0, c: WHISPER_OLD_SAMPLE_SECONDS / 90.0 };

#[cfg(test)]
mod tests {
    use super::*;

    /// A value on a limit is in the better step, for both directions; one step
    /// past it is in the next.
    #[test]
    fn a_value_on_a_limit_is_in_the_better_step() {
        for (value, grade) in [(100.0, Grade::A), (99.9, Grade::B), (50.0, Grade::B), (49.9, Grade::C), (30.0, Grade::C), (29.9, Grade::D), (0.0, Grade::D)] {
            assert_eq!(LLM.grade(value), grade, "{value} tokens/s");
        }
        for (value, grade) in [(30.0, Grade::A), (30.1, Grade::B), (70.0, Grade::B), (70.1, Grade::C), (160.0, Grade::C), (160.1, Grade::D)] {
            assert_eq!(EMBEDDING.grade(value), grade, "{value} ms");
        }
    }

    /// The old screen's limits, kept as they were.
    #[test]
    fn the_old_steps_are_kept() {
        assert_eq!((OCR.a, OCR.b, OCR.c), (4_000.0, 7_000.0, 10_000.0));
        assert_eq!((FACES.a, FACES.b, FACES.c), (300.0, 600.0, 900.0));
        assert_eq!((CLIP.a, CLIP.b, CLIP.c), (150.0, 400.0, 1_000.0));
        assert_eq!(OCR.grade(7_000.0), Grade::B);
        assert_eq!(FACES.grade(901.0), Grade::D);
        assert_eq!(CLIP.grade(150.0), Grade::A);
    }

    /// Whisper's steps are the old seconds for the old sample, as a ratio: a
    /// transcription that took 15 / 30 / 90 seconds for 32.879 seconds of sound
    /// is on the A / B / C limit, and one second more is the step below.
    #[test]
    fn whisper_is_the_old_seconds_as_a_ratio() {
        for (seconds, grade, slower) in [(15.0, Grade::A, Grade::B), (30.0, Grade::B, Grade::C), (90.0, Grade::C, Grade::D)] {
            assert_eq!(WHISPER.grade(WHISPER_OLD_SAMPLE_SECONDS / seconds), grade, "{seconds} s");
            assert_eq!(WHISPER.grade(WHISPER_OLD_SAMPLE_SECONDS / (seconds + 1.0)), slower, "{seconds} s + 1");
        }
        // The same speed is the same grade for a sound of another length.
        assert_eq!(WHISPER.grade(60.0 / 27.0), Grade::A);
    }

    #[test]
    fn a_grade_is_written_as_its_letter() {
        assert_eq!(serde_json::to_string(&Grade::C).unwrap(), "\"C\"");
        assert_eq!(serde_json::from_str::<Grade>("\"A\"").unwrap(), Grade::A);
    }
}
