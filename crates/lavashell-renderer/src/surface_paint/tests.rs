// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use crate::test_font::no_system_fonts;
use crate::test_surfaces::{EFFECT_SURFACE, WIDE_SURFACE, grayscale_text};
use lavashell_core::prelude::{Brush, Density, DpExt, DrawCommand, SceneTree};
use lavashell_store::Store;
use std::convert::Infallible;
use std::time::Duration;

fn viewport() -> Viewport {
    Viewport::new(EFFECT_SURFACE.size(), Density::ONE)
}

fn whole() -> Rect {
    Rect::from_size(viewport().size)
}

fn scene() -> Result<SceneSnapshot, TestError> {
    let fill = DrawCommand::Fill {
        shape: Rect::new(0.dp(), 0.dp(), 10.dp(), 10.dp()).into(),
        brush: Brush::Solid(Color::WHITE),
    };
    Ok(SceneTree::with_leaf([fill])?.snapshot())
}

fn inputs(lineage: TreeId) -> PixelInputs {
    PixelInputs {
        lineage,
        scene_generation: None,
        quality: QualityChange::Unchanged,
    }
}

type ReadContents = fn() -> Result<SurfaceContents, TestError>;

fn current() -> ReadContents {
    || Ok(SurfaceContents::Current)
}

fn outdated() -> ReadContents {
    || Ok(SurfaceContents::Outdated)
}

fn unreadable() -> Result<SurfaceContents, TestError> {
    Err(TestError::Unexpected(
        "a repaint without a read of the target",
    ))
}

#[test]
fn an_unchanged_frame_of_one_lineage_damages_nothing() -> Result<(), TestError> {
    let snapshot = scene()?;
    let shown = snapshot.at(Duration::ZERO);
    let mut damage = SurfaceDamage::default();
    let unchanged = inputs(snapshot.lineage());
    assert_eq!(
        damage.area(shown, viewport(), &unchanged, current())?,
        Some(whole())
    );
    assert_eq!(damage.area(shown, viewport(), &unchanged, current())?, None);
    Ok(())
}

#[test]
fn another_lineage_repaints_everything_without_reading_the_target() -> Result<(), TestError> {
    let snapshot = scene()?;
    let shown = snapshot.at(Duration::ZERO);
    let other = inputs(SceneTree::default().snapshot().lineage());
    let mut damage = SurfaceDamage::default();
    let _damage_of_the_first_frame_is_not_checked =
        damage.area(shown, viewport(), &inputs(snapshot.lineage()), current())?;
    assert_eq!(
        damage.area(shown, viewport(), &other, unreadable)?,
        Some(whole())
    );
    assert_eq!(damage.area(shown, viewport(), &other, current())?, None);
    Ok(())
}

#[test]
fn lost_pixels_damage_the_whole_viewport() -> Result<(), TestError> {
    let snapshot = scene()?;
    let shown = snapshot.at(Duration::ZERO);
    let unchanged = inputs(snapshot.lineage());
    let mut damage = SurfaceDamage::default();
    let _damage_of_the_first_frame_is_not_checked =
        damage.area(shown, viewport(), &unchanged, current())?;
    assert_eq!(
        damage.area(shown, viewport(), &unchanged, outdated())?,
        Some(whole())
    );
    Ok(())
}

#[test]
fn a_new_quality_or_scene_image_damages_everything() -> Result<(), TestError> {
    let snapshot = scene()?;
    let shown = snapshot.at(Duration::ZERO);
    let unchanged = inputs(snapshot.lineage());
    let altered = [
        PixelInputs {
            quality: QualityChange::Changed,
            ..inputs(snapshot.lineage())
        },
        PixelInputs {
            scene_generation: Some(1),
            ..inputs(snapshot.lineage())
        },
        PixelInputs {
            scene_generation: Some(0),
            ..inputs(snapshot.lineage())
        },
    ];
    for changed in altered {
        let mut damage = SurfaceDamage::default();
        let _damage_of_the_first_frame_is_not_checked =
            damage.area(shown, viewport(), &unchanged, current())?;
        assert_eq!(
            damage.area(shown, viewport(), &changed, current())?,
            Some(whole())
        );
    }
    Ok(())
}

#[test]
fn an_invalidated_surface_damages_the_whole_viewport_next() -> Result<(), TestError> {
    let snapshot = scene()?;
    let shown = snapshot.at(Duration::ZERO);
    let unchanged = inputs(snapshot.lineage());
    let mut damage = SurfaceDamage::default();
    let _damage_of_the_first_frame_is_not_checked =
        damage.area(shown, viewport(), &unchanged, current())?;
    damage.invalidate();
    assert_eq!(
        damage.area(shown, viewport(), &unchanged, current())?,
        Some(whole())
    );
    Ok(())
}

#[test]
fn a_new_scale_damages_everything_and_an_unchanged_one_nothing() -> Result<(), TestError> {
    let snapshot = scene()?;
    let shown = snapshot.at(Duration::ZERO);
    let unchanged = inputs(snapshot.lineage());
    let wide = PixelScale::filling(viewport(), WIDE_SURFACE.pixel_size())?;
    let mut damage = SurfaceDamage::default();
    damage.draw_at(PixelScale::SQUARE);
    let _damage_of_the_first_frame_is_not_checked =
        damage.area(shown, viewport(), &unchanged, current())?;
    damage.draw_at(PixelScale::SQUARE);
    assert_eq!(damage.area(shown, viewport(), &unchanged, current())?, None);
    damage.draw_at(wide);
    assert_eq!(
        damage.area(shown, viewport(), &unchanged, current())?,
        Some(whole())
    );
    Ok(())
}

#[test]
fn a_new_outline_repaints_every_pixel_of_an_unchanged_frame() -> Result<(), TestError> {
    let snapshot = scene()?;
    let streams = StreamFrames::default();
    let request = FrameRequest {
        surface: SurfaceId::numbered(0),
        scaled_viewport: ScaledViewport {
            viewport: viewport(),
            scale: PixelScale::SQUARE,
        },
        time: FrameTime::default(),
        snapshot: &snapshot,
        scene: None,
        streams: &streams,
    };
    let mut registered = Store::default();
    crate::register::register(&mut registered);
    let mut painter = Painter::new(&registered, &no_system_fonts(), grayscale_text())?;
    let mut paint = SurfacePaint::new(DamageMode::Tracked, None);
    let mut plan_scissor = |paint: &mut SurfacePaint| {
        (painter.plan_frame(paint, request, || {
            Ok::<_, Infallible>(SurfaceContents::Current)
        }))
        .map(ExecutionPlan::scissor)
    };
    let everything = plan_scissor(&mut paint)?;
    let unchanged = plan_scissor(&mut paint)?;
    paint.set_outline(Some(PathData::default()));
    let outlined = plan_scissor(&mut paint)?;
    assert_ne!(unchanged, everything);
    assert_eq!(outlined, everything);
    Ok(())
}
