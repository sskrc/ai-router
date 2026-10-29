//! The scores the tests read: the official examples and a header to build
//! small ones on.

/// `examples/score.abc` of multimodal-art-projection/YuE (Apache-2.0,
/// Copyright (c) 2026 the YuE2 authors): a melody with triad chords.
pub const SCORE: &str = r#"X:1
T:
M:4/4
L:1/16
Q:1/4=88
V: Vocal clef=treble name="Vocal Melody" snm="Vocal"
V: Ins clef=treble name="Ins Melody" snm="Inst."
K:C
% verse
V: Vocal
"C"E2G2A2G2E2D2C4|"G"D2E2G2E2D2C2D4|"Am"E2G2A2c2B2A2G4|"F"F2E2D2E2G2E2C4|
V: Ins
Z4|
% chorus
V: Vocal
"C"G2A2c2B2A2G2E4|"F"F2A2G2E2D2E2G4|"G"A2c2B2A2G2E2D4|"C"E2G2A2G2E2D2C4|
V: Ins
Z4|
"#;

/// `examples/score-jazz.abc` of the same repository (Apache-2.0): the same
/// melody reharmonized with seventh chords.
pub const SCORE_JAZZ: &str = r#"X:1
T:
M:4/4
L:1/16
Q:1/4=88
V: Vocal clef=treble name="Vocal Melody" snm="Vocal"
V: Ins clef=treble name="Ins Melody" snm="Inst."
K:C
% verse
V: Vocal
"Cmaj7"E2G2A2G2E2D2C4|"G7"D2E2G2E2D2C2D4|"Am7"E2G2A2c2B2A2G4|"Fmaj7"F2E2D2E2G2E2C4|
V: Ins
Z4|
% chorus
V: Vocal
"Cmaj7"G2A2c2B2A2G2E4|"Fmaj7"F2A2G2E2D2E2G4|"G7"A2c2B2A2G2E2D4|"Cmaj7"E2G2A2G2E2D2C4|
V: Ins
Z4|
"#;

/// `examples/melody.abc` of the same repository (Apache-2.0): the same
/// melody without chord symbols.
pub const MELODY: &str = r#"X:1
T:
M:4/4
L:1/16
Q:1/4=88
V: Vocal clef=treble name="Vocal Melody" snm="Vocal"
V: Ins clef=treble name="Ins Melody" snm="Inst."
K:C
% verse
V: Vocal
E2G2A2G2E2D2C4|D2E2G2E2D2C2D4|E2G2A2c2B2A2G4|F2E2D2E2G2E2C4|
V: Ins
Z4|
% chorus
V: Vocal
G2A2c2B2A2G2E4|F2A2G2E2D2E2G4|A2c2B2A2G2E2D4|E2G2A2G2E2D2C4|
V: Ins
Z4|
"#;

/// The eight header lines with this meter, `L:1/<unit>`, tempo and key.
pub fn header(meter: &str, unit: u32, bpm: u32, key: &str) -> String {
    format!(
        "X:1\nT:\nM:{meter}\nL:1/{unit}\nQ:1/4={bpm}\n\
         V: Vocal clef=treble name=\"Vocal Melody\" snm=\"Vocal\"\n\
         V: Ins clef=treble name=\"Ins Melody\" snm=\"Inst.\"\nK:{key}\n"
    )
}
