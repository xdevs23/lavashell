// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::frame::FrameTime;
use lavashell_renderer::DrawFailures;

#[derive(Default)]
pub struct PaneDelivery {
    set_in_frame: Option<u64>,
}

impl PaneDelivery {
    pub const fn record_set_in(&mut self, frame: FrameTime) {
        self.set_in_frame = Some(frame.sequence);
    }

    pub fn take_draws_left_out_of_delivery(
        &mut self,
        submitted: FrameTime,
        left_out: DrawFailures,
    ) -> Option<DrawFailures> {
        let set_in = self.set_in_frame?;
        (submitted.sequence > set_in).then(|| {
            self.set_in_frame = None;
            left_out
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lavashell_renderer::{DrawFailure, StreamRejection};

    fn frame(sequence: u64) -> FrameTime {
        FrameTime {
            sequence,
            ..FrameTime::default()
        }
    }

    fn failed_import() -> DrawFailures {
        [DrawFailure::StreamRejected(StreamRejection::ImportFailed)]
            .into_iter()
            .collect()
    }

    #[test]
    fn frames_submitted_up_to_the_one_that_set_the_pane_do_not_deliver_it() {
        let mut delivery = PaneDelivery::default();
        delivery.record_set_in(frame(7));
        let delivered = [6, 7, 8].map(|sequence| {
            delivery.take_draws_left_out_of_delivery(frame(sequence), DrawFailures::default())
        });
        assert_eq!(delivered, [None, None, Some(DrawFailures::default())]);
    }

    #[test]
    fn a_pane_is_delivered_once() {
        let mut delivery = PaneDelivery::default();
        delivery.record_set_in(frame(3));
        let delivered = [4, 5].map(|sequence| {
            delivery.take_draws_left_out_of_delivery(frame(sequence), DrawFailures::default())
        });
        assert_eq!(delivered, [Some(DrawFailures::default()), None]);
    }

    #[test]
    fn a_pane_is_delivered_with_the_draws_left_out_of_the_frame_that_delivers_it() {
        let mut delivery = PaneDelivery::default();
        delivery.record_set_in(frame(3));
        let delivered = delivery.take_draws_left_out_of_delivery(frame(4), failed_import());
        assert_eq!(delivered, Some(failed_import()));
    }

    #[test]
    fn no_frame_delivers_a_pane_before_one_is_set() {
        let mut delivery = PaneDelivery::default();
        let delivered = delivery.take_draws_left_out_of_delivery(frame(1), failed_import());
        assert_eq!(delivered, None);
    }
}
