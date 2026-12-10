// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::error::GpuDrawError;
use crate::packing::test_support::{NoExternalImages, SurfacePacker};
use lavashell_draw::{
    AffineTransform, DrawError, FramePlanner, FrameSession, OutputHeadroom, Paint, PixelExtent,
    PixelRect, RetainedLeaf, RoundedRect, WorkingColor,
};
use lavashell_draw_shaders::records::PlacementRecord;
use lavashell_test_draw_gpu::StandInSampling;
use std::num::TryFromIntError;
use std::sync::Arc;

const SIDE: u32 = 128;

#[derive(Debug, thiserror::Error)]
enum LeafPackTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Gpu(#[from] GpuDrawError),
    #[error(transparent)]
    IntegerRange(#[from] TryFromIntError),
    #[error("expected a resident packed leaf in instance space")]
    MissingResidentLeaf,
}

fn pack_leaf_at(
    packer: &mut SurfacePacker,
    leaf: &RetainedLeaf,
    offset: [f64; 2],
    outer_clip: Option<RoundedRect>,
    commit: bool,
) -> Result<(), LeafPackTestFailure> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
    let shift = AffineTransform::translation(offset[0], offset[1])?;
    draft.draw(|frame| {
        let place = |inner: &mut lavashell_draw::LeafDraft| {
            inner.transformed(shift, |moved| moved.place_retained(leaf));
        };
        match outer_clip {
            Some(clip) => frame.clipped(clip, place),
            None => place(frame),
        }
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    packer.pack_plan(&plan, &NoExternalImages, OutputHeadroom::Unbounded, commit)?;
    Ok(())
}

fn resident_packed(
    packer: &SurfacePacker,
    leaf: &RetainedLeaf,
) -> Result<Arc<PackedLeaf<StandInSampling>>, LeafPackTestFailure> {
    let key = LeafKey {
        id: leaf.id().clone(),
        occurrence: 0,
    };
    packer
        .space
        .leaf(&key)
        .map(|resident| Arc::clone(&resident.packed))
        .ok_or(LeafPackTestFailure::MissingResidentLeaf)
}

fn card_leaf() -> Result<RetainedLeaf, DrawError> {
    let rect = RoundedRect::sharp(PixelRect::from_origin_size(0.0, 0.0, 40.0, 20.0)?);
    let paint = Paint::solid(WorkingColor::from_srgb_u8(180, 70, 90, 255));
    RetainedLeaf::record(|leaf| leaf.fill_rounded_rect(rect, paint))
}

#[test]
fn integer_scrolling_a_retained_leaf_reuses_its_packed_body_and_writes_only_its_header()
-> Result<(), LeafPackTestFailure> {
    let leaf = card_leaf()?;
    let mut packer = SurfacePacker::new(SIDE)?;

    pack_leaf_at(&mut packer, &leaf, [10.25, 12.5], None, true)?;
    let initial_packed = resident_packed(&packer, &leaf)?;
    let initial_staged = packer.frame.staged_bytes.len();
    assert!(initial_staged > size_of::<PlacementRecord>());

    pack_leaf_at(&mut packer, &leaf, [10.25, 48.5], None, true)?;
    let scrolled_packed = resident_packed(&packer, &leaf)?;
    assert!(Arc::ptr_eq(&initial_packed, &scrolled_packed));
    assert_eq!(packer.frame.space_writes.len(), 1);
    assert_eq!(
        usize::try_from(packer.frame.space_writes[0].size.get())?,
        size_of::<PlacementRecord>()
    );

    pack_leaf_at(&mut packer, &leaf, [10.25, 48.5], None, true)?;
    assert!(Arc::ptr_eq(
        &initial_packed,
        &resident_packed(&packer, &leaf)?
    ));
    assert_eq!(packer.frame.space_writes, Vec::new());

    let clip = RoundedRect::sharp(PixelRect::from_origin_size(0.0, 0.0, 100.0, 100.0)?);
    pack_leaf_at(&mut packer, &leaf, [10.25, 64.5], Some(clip), true)?;
    assert!(Arc::ptr_eq(
        &initial_packed,
        &resident_packed(&packer, &leaf)?
    ));
    Ok(())
}

#[test]
fn uncommitted_scroll_and_eviction_roll_back_cleanly_on_the_next_frame()
-> Result<(), LeafPackTestFailure> {
    let first = card_leaf()?;
    let second = card_leaf()?;
    let mut packer = SurfacePacker::new(SIDE)?;

    pack_leaf_at(&mut packer, &first, [4.0, 8.0], None, true)?;
    let committed_packed = resident_packed(&packer, &first)?;
    let committed_end = packer.space.end();
    let first_key = LeafKey {
        id: first.id().clone(),
        occurrence: 0,
    };
    let committed_header = packer
        .space
        .leaf(&first_key)
        .ok_or(LeafPackTestFailure::MissingResidentLeaf)?
        .header;

    pack_leaf_at(&mut packer, &first, [4.0, 32.0], None, false)?;
    assert_ne!(
        packer
            .space
            .leaf(&first_key)
            .ok_or(LeafPackTestFailure::MissingResidentLeaf)?
            .header,
        committed_header
    );

    pack_leaf_at(&mut packer, &second, [4.0, 8.0], None, false)?;
    assert!(packer.space.leaf(&first_key).is_none());

    pack_leaf_at(&mut packer, &first, [4.0, 8.0], None, true)?;
    assert_eq!(packer.space.end(), committed_end);
    assert!(Arc::ptr_eq(
        &committed_packed,
        &resident_packed(&packer, &first)?
    ));
    assert_eq!(packer.frame.space_writes, Vec::new());
    Ok(())
}
