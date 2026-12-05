// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_pausing_stream_hands_out_each_piece_after_its_interruption() {
    let pieces = [
        Piece {
            arrives_after: Interruption::Pause,
            length: 2,
        },
        Piece {
            arrives_after: Interruption::Signal,
            length: 0,
        },
        Piece {
            arrives_after: Interruption::Pause,
            length: 3,
        },
    ];
    let mut stream = PausingStream::new(&[1, 2, 3, 4, 5, 6], &pieces);
    let hand_out_next = || {
        let handed_out = stream.fill_buf().map(<[u8]>::to_vec);
        stream.consume(handed_out.as_ref().map_or(0, Vec::len));
        handed_out.map_err(|error| error.kind())
    };
    assert_eq!(
        std::iter::repeat_with(hand_out_next)
            .take(7)
            .collect::<Vec<_>>(),
        [
            Err(io::ErrorKind::WouldBlock),
            Ok(vec![1, 2]),
            Err(io::ErrorKind::Interrupted),
            Err(io::ErrorKind::WouldBlock),
            Ok(vec![3, 4, 5]),
            Ok(vec![6]),
            Ok(vec![]),
        ]
    );
}
