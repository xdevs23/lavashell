// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::input_method::OffBoundary;

fn state(text: &str, cursor: usize, anchor: usize) -> ExpectedText {
    ExpectedText {
        text: text.to_owned(),
        cursor,
        anchor,
    }
}

fn seen(text: &str, cursor: usize, anchor: usize) -> Result<SurroundingText, OffBoundary> {
    SurroundingText::new(text.into(), cursor, anchor)
}

#[test]
fn a_seen_state_matches_every_expected_state_up_to_it() -> Result<(), OffBoundary> {
    let mut echoes = Echoes::default();
    echoes.expect([state("a", 1, 1), state("ab", 2, 2), state("ab", 0, 2)]);
    assert_eq!(echoes.recognize(&seen("ab", 2, 2)?), EchoRecognition::Echo);
    assert_eq!(
        echoes.recognize(&seen("a", 1, 1)?),
        EchoRecognition::Unexpected
    );
    assert_eq!(echoes.recognize(&seen("ab", 0, 2)?), EchoRecognition::Echo);
    assert_eq!(
        echoes.recognize(&seen("ab", 2, 2)?),
        EchoRecognition::Unexpected
    );
    Ok(())
}

#[test]
fn a_state_seen_again_stays_an_echo_until_a_later_state_is_seen() -> Result<(), OffBoundary> {
    let mut echoes = Echoes::default();
    echoes.expect([state("a", 1, 1), state("a", 1, 1)]);
    echoes.expect([state("a", 1, 1), state("a", 0, 1)]);
    assert_eq!(echoes.recognize(&seen("a", 1, 1)?), EchoRecognition::Echo);
    assert_eq!(echoes.recognize(&seen("a", 1, 1)?), EchoRecognition::Echo);
    assert_eq!(echoes.recognize(&seen("a", 0, 1)?), EchoRecognition::Echo);
    assert_eq!(
        echoes.recognize(&seen("a", 1, 1)?),
        EchoRecognition::Unexpected
    );
    echoes.forget();
    assert_eq!(
        echoes.recognize(&seen("a", 0, 1)?),
        EchoRecognition::Unexpected
    );
    Ok(())
}
