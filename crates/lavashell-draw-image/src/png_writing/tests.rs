// SPDX-License-Identifier: GPL-3.0-only
use super::{CodedPrimaries, CodedTransfer, IDENTITY_MATRIX};
use moxcms::{CicpColorPrimaries, CmsError, MatrixCoefficients, TransferCharacteristics};

#[test]
fn the_code_points_written_into_a_cicp_chunk_name_what_the_color_library_reads_from_them()
-> Result<(), CmsError> {
    let primaries = |coded: CodedPrimaries| CicpColorPrimaries::try_from(coded.code());
    let transfer = |coded: CodedTransfer| TransferCharacteristics::try_from(coded.code());
    assert_eq!(
        primaries(CodedPrimaries::DisplayP3)?,
        CicpColorPrimaries::Smpte432
    );
    assert_eq!(
        primaries(CodedPrimaries::Bt2020)?,
        CicpColorPrimaries::Bt2020
    );
    assert_eq!(
        transfer(CodedTransfer::Srgb)?,
        TransferCharacteristics::Srgb
    );
    assert_eq!(
        transfer(CodedTransfer::PerceptualQuantizer)?,
        TransferCharacteristics::Smpte2084
    );
    assert_eq!(
        MatrixCoefficients::try_from(IDENTITY_MATRIX)?,
        MatrixCoefficients::Identity
    );
    Ok(())
}
