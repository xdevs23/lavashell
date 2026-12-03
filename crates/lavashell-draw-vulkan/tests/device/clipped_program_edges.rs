// SPDX-License-Identifier: GPL-3.0-only
use super::programs::{ProgramInput, ProgramsByInput};
use super::{VulkanTestFailure, parity_with_reference, record, rounded};
use lavashell_draw::{AffineTransform, FrameSession, Paint, PixelExtent, WorkingColor};

const CELL_SIDE: u32 = 64;
const COLUMNS: u32 = 8;
const ROWS: u32 = 2;

#[test]
fn programs_on_clipped_edge_pixels_whose_quad_neighbours_are_discarded_match_the_reference()
-> Result<(), VulkanTestFailure> {
    let programs = ProgramsByInput::new()?;
    let lens = rounded([2.0, 31.0, 8.0, 37.0], 2.0)?;
    let (width, height) = (CELL_SIDE * COLUMNS, CELL_SIDE * ROWS);
    let backdrop = rounded([0.0, 0.0, f64::from(width), f64::from(height)], 0.0)?;
    let cells = (0..COLUMNS * ROWS)
        .map(|cell| {
            let origin = [cell % COLUMNS, cell / COLUMNS].map(|at| f64::from(at * CELL_SIDE));
            let step = f64::from(cell);
            let shift = step * 0.137;
            let clip = rounded(
                [
                    origin[0] + 3.0 + shift,
                    origin[1] + 2.5,
                    origin[0] + 50.5,
                    origin[1] + 47.0,
                ],
                9.0,
            )?;
            let placed =
                AffineTransform::translation(origin[0] + 6.375 + shift, origin[1] + 4.625 + shift)?
                    .concat(AffineTransform::rotation(0.05 + step * 0.071)?)?;
            Ok((clip, placed))
        })
        .collect::<Result<Vec<_>, VulkanTestFailure>>()?;
    for input in ProgramInput::ALL {
        let mut session = FrameSession::default();
        let scene = record(&mut session, PixelExtent::new(width, height)?, |draft| {
            draft.draw(|frame| {
                frame.fill_rounded_rect(
                    backdrop,
                    Paint::solid(WorkingColor::from_srgb_u8(200, 60, 120, 255)),
                );
                for (clip, placed) in &cells {
                    frame.clipped(*clip, |clipped| {
                        clipped.transformed(*placed, |turned| programs.run(turned, lens, input));
                    });
                }
            });
        });
        parity_with_reference(scene)?
            .assert_within_bounds(&format!("{input:?} programs on clipped edge pixels"));
    }
    Ok(())
}
