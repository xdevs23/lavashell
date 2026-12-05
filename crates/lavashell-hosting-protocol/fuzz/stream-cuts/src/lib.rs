// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use arbitrary::Arbitrary;
use lavashell_test_frame_streams::Piece;

#[derive(Arbitrary, Debug)]
pub struct CutStream<Sent> {
    pub sent: Sent,
    pub pieces: Vec<Piece>,
}
