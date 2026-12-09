// SPDX-License-Identifier: GPL-3.0-only

use super::{AttachmentOutOfOrder, AttachmentSequence, AttachmentsExhausted};
use crate::AttachmentIndex;

#[test]
fn attachments_are_admitted_from_zero_in_steps_of_one() {
    let after_none = AttachmentSequence::new().after([]);
    assert_eq!(after_none, Ok(AttachmentSequence::new()));
    let after_two =
        after_none.and_then(|sequence| sequence.after([AttachmentIndex(0), AttachmentIndex(1)]));
    assert_eq!(
        after_two.and_then(|sequence| sequence.after([AttachmentIndex(2)])),
        Ok(AttachmentSequence {
            next: Some(AttachmentIndex(3))
        })
    );
}

#[test]
fn a_skipped_or_repeated_attachment_is_refused() {
    let after_first = AttachmentSequence {
        next: Some(AttachmentIndex(1)),
    };
    for found in [AttachmentIndex(0), AttachmentIndex(2)] {
        assert_eq!(
            after_first.after([found]),
            Err(AttachmentOutOfOrder::NotNext {
                expected: AttachmentIndex(1),
                found,
            })
        );
    }
}

#[test]
fn no_attachment_is_admitted_after_the_last_index() {
    let at_last = AttachmentSequence {
        next: Some(AttachmentIndex(u64::MAX)),
    };
    assert_eq!(
        at_last
            .after([AttachmentIndex(u64::MAX)])
            .and_then(|sequence| sequence.after([AttachmentIndex(0)])),
        Err(AttachmentOutOfOrder::AfterLastIndex {
            found: AttachmentIndex(0)
        })
    );
}

#[test]
fn next_index_yields_the_last_index_and_exhausts_afterward() {
    let mut at_last = AttachmentSequence {
        next: Some(AttachmentIndex(u64::MAX)),
    };
    let mut trial = at_last;
    assert_eq!(trial.next_index(), Ok(AttachmentIndex(u64::MAX)));
    assert_eq!(trial.next_index(), Err(AttachmentsExhausted));
    assert_eq!(at_last.next_index(), Ok(AttachmentIndex(u64::MAX)));
    assert_eq!(at_last.next_index(), Err(AttachmentsExhausted));
}
