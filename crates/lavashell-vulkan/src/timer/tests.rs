// SPDX-License-Identifier: GPL-3.0-only
use super::Ticks;
use crate::Error;

const THIRTY_SIX_BIT_COUNTER: u64 = (1 << 36) - 1;

#[test]
fn a_span_counts_the_ticks_from_its_start_to_its_end_across_a_wrap_of_the_counter() {
    let before_the_wrap = Ticks(THIRTY_SIX_BIT_COUNTER - 2);
    assert!(matches!(
        Ticks::spanned(THIRTY_SIX_BIT_COUNTER, before_the_wrap, Ticks(5)),
        Ok(Ticks(8))
    ));
}

#[test]
fn a_span_whose_end_was_stamped_before_its_start_is_refused() {
    assert!(matches!(
        Ticks::spanned(THIRTY_SIX_BIT_COUNTER, Ticks(10), Ticks(5)),
        Err(Error::TimerSpanReversed)
    ));
}
