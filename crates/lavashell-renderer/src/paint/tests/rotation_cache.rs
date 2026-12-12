// SPDX-License-Identifier: GPL-3.0-only
use super::{CARD, LIGHT, Screen, fill, leaf, rect, tree};
use crate::PacketCaching;
use crate::test_error::TestError;
use lavashell_core::animation::{
    Easing, Keyframe, Keyframes, Playback, Playing, Program, Repeat, Timing,
};
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::{
    Change, Content, Group, Node, Packet, SceneNodeId, Slot, TransformMotion,
};
use lavashell_test_fixtures::{insert, show_all};
use std::sync::Arc;
use std::time::Duration;

fn spinner_commands() -> Result<Vec<DrawCommand>, TestError> {
    Ok(vec![
        DrawCommand::EffectLayer {
            bounds: rect(10.0, 6.0, 16.0, 16.0),
            blend: BlendMode::SourceOver,
            blur: NonNegativeDp::try_new(1.0.dp())?,
            filter: None,
        },
        DrawCommand::Path {
            start: Point::new(Dp::new(12.0), Dp::new(14.0)),
            segments: vec![
                Segment::Cubic {
                    first_control: Point::new(Dp::new(12.0), Dp::new(8.0)),
                    second_control: Point::new(Dp::new(24.0), Dp::new(8.0)),
                    to: Point::new(Dp::new(24.0), Dp::new(14.0)),
                },
                Segment::Line(Point::new(Dp::new(18.0), Dp::new(20.0))),
            ]
            .into(),
            closed: false,
            brush: LIGHT.into(),
            stroke: Some(Dp::new(2.0)),
        },
        DrawCommand::Restore,
    ])
}

#[test]
fn a_rotating_group_hits_the_packet_cache_across_all_angles_at_fractional_density()
-> Result<(), TestError> {
    let frames = Keyframes::new([
        Keyframe::new(Duration::ZERO, Radians::ZERO).easing(Easing::Linear),
        Keyframe::new(Duration::from_millis(3600), Radians::TAU),
    ])?;
    let playback = Playback {
        repeat: Repeat::Forever,
        ..Playback::default()
    };
    let playing = Playing::new(
        Radians::TAU,
        Program::Frames { frames, playback },
        Timing::from_start(Duration::ZERO),
    )?;
    let pivot = Point::new(Dp::new(18.0), Dp::new(14.0));
    let rotating = Group {
        transform: Slot::Motion(Box::new(TransformMotion::Rotate {
            angle: playing,
            pivot,
        })),
        ..Group::default()
    };
    let scene = tree([
        insert(1, None, 0, Node::Group(rotating)),
        leaf(2, Some(1), spinner_commands()?)?,
    ])?;
    let snapshot = scene.snapshot();
    let dp_to_output = Affine::scale(2.625, 2.625);
    let mut cached = Screen::new(105, 84, dp_to_output)?;
    let mut uncached = Screen::new(105, 84, dp_to_output)?;
    uncached.painter.set_packet_caching(PacketCaching::Disabled);
    let damage = Some(rect(0.0, 0.0, 40.0, 32.0));
    for step in 0..36_u64 {
        let at = Duration::from_millis(step * 100);
        cached.paint_snapshot_at(&snapshot, at, damage)?;
        if step % 7 == 0 {
            uncached.paint_snapshot_at(&snapshot, at, damage)?;
            assert_eq!(cached.pixels(), uncached.pixels(), "step {step}");
        }
    }
    let stats = cached.painter.render_stats();
    assert_eq!((stats.cache_misses, stats.cache_hits), (1, 35));
    Ok(())
}

#[test]
fn a_canvas_packet_wrapped_in_a_changing_rotation_hits_the_packet_cache() -> Result<(), TestError> {
    let inner = spinner_commands()?;
    let pivot = Point::new(Dp::new(18.0), Dp::new(14.0));
    let packet_at = |angle: Radians| -> Result<Packet, TestError> {
        let mut commands = Vec::with_capacity(inner.len() + 3);
        commands.push(DrawCommand::Save);
        commands.push(DrawCommand::Transform(Affine::rotate_about(pivot, angle)));
        commands.extend(inner.iter().cloned());
        commands.push(DrawCommand::Restore);
        Ok(Packet::new(Arc::from(commands))?)
    };
    let mut scene = SceneTree::default();
    show_all(
        &mut scene,
        [insert(
            1,
            None,
            0,
            Node::Leaf(Content::Packet(packet_at(Radians::ZERO)?)),
        )],
    )?;
    let dp_to_output = Affine::scale(2.625, 2.625);
    let mut cached = Screen::new(105, 84, dp_to_output)?;
    let mut uncached = Screen::new(105, 84, dp_to_output)?;
    uncached.painter.set_packet_caching(PacketCaching::Disabled);
    let damage = Some(rect(0.0, 0.0, 40.0, 32.0));
    for step in 0..36_u32 {
        let angle = Radians::from_degrees(f64::from(step * 10));
        if step > 0 {
            show_all(
                &mut scene,
                [Change::SetContent {
                    id: SceneNodeId(1),
                    content: Content::Packet(packet_at(angle)?),
                }],
            )?;
        }
        cached.paint(&scene, damage)?;
        if step % 7 == 0 {
            uncached.paint(&scene, damage)?;
            assert_eq!(cached.pixels(), uncached.pixels(), "step {step}");
        }
    }
    let stats = cached.painter.render_stats();
    assert_eq!((stats.cache_misses, stats.cache_hits), (1, 35));
    Ok(())
}

#[test]
fn a_packet_with_sibling_transformed_scopes_is_not_split_and_matches_uncached_pixels()
-> Result<(), TestError> {
    let build = |second_angle: Radians| -> Result<Packet, TestError> {
        let commands = vec![
            DrawCommand::Save,
            DrawCommand::Transform(Affine::rotate_about(
                Point::new(Dp::new(10.0), Dp::new(10.0)),
                0.4.rad(),
            )),
            fill(rect(6.0, 6.0, 8.0, 8.0), CARD),
            DrawCommand::Restore,
            DrawCommand::Save,
            DrawCommand::Transform(Affine::rotate_about(
                Point::new(Dp::new(26.0), Dp::new(16.0)),
                second_angle,
            )),
            fill(rect(22.0, 12.0, 8.0, 8.0), LIGHT),
            DrawCommand::Restore,
        ];
        Ok(Packet::new(Arc::from(commands))?)
    };
    let mut scene = SceneTree::default();
    show_all(
        &mut scene,
        [insert(
            1,
            None,
            0,
            Node::Leaf(Content::Packet(build(Radians::ZERO)?)),
        )],
    )?;
    let mut cached = Screen::unscaled()?;
    let mut uncached = Screen::unscaled()?;
    uncached.painter.set_packet_caching(PacketCaching::Disabled);
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());
    show_all(
        &mut scene,
        [Change::SetContent {
            id: SceneNodeId(1),
            content: Content::Packet(build(1.2.rad())?),
        }],
    )?;
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());
    let stats = cached.painter.render_stats();
    assert_eq!((stats.cache_misses, stats.cache_hits), (2, 0));
    Ok(())
}

#[test]
fn a_scaling_outer_transform_stays_unsplit_and_matches_uncached_pixels() -> Result<(), TestError> {
    let body = [
        DrawCommand::EffectLayer {
            bounds: rect(4.0, 3.0, 12.0, 10.0),
            blend: BlendMode::SourceOver,
            blur: NonNegativeDp::try_new(1.5.dp())?,
            filter: None,
        },
        fill(rect(6.0, 5.0, 8.0, 6.0), CARD),
        DrawCommand::Restore,
    ];
    let packet_at = |scale: f64| -> Result<Packet, TestError> {
        let mut commands = Vec::with_capacity(body.len() + 3);
        commands.push(DrawCommand::Save);
        commands.push(DrawCommand::Transform(Affine::scale(scale, scale)));
        commands.extend(body.iter().cloned());
        commands.push(DrawCommand::Restore);
        Ok(Packet::new(Arc::from(commands))?)
    };
    let first = packet_at(2.0)?;
    let second = packet_at(3.0)?;
    assert_eq!(first.outer_rigid_transform(), None);
    assert_eq!(second.outer_rigid_transform(), None);
    let mut scene = SceneTree::default();
    show_all(
        &mut scene,
        [insert(1, None, 0, Node::Leaf(Content::Packet(first)))],
    )?;
    let mut cached = Screen::new(60, 48, Affine::IDENTITY)?;
    let mut uncached = Screen::new(60, 48, Affine::IDENTITY)?;
    uncached.painter.set_packet_caching(PacketCaching::Disabled);
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());
    show_all(
        &mut scene,
        [Change::SetContent {
            id: SceneNodeId(1),
            content: Content::Packet(second),
        }],
    )?;
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());
    let stats = cached.painter.render_stats();
    assert_eq!((stats.cache_misses, stats.cache_hits), (2, 0));
    Ok(())
}

#[test]
fn changing_inner_commands_under_the_same_outer_rotation_misses_and_renders_new_pixels()
-> Result<(), TestError> {
    let pivot = Point::new(Dp::new(16.0), Dp::new(14.0));
    let packet = |color: Color| -> Result<Packet, TestError> {
        Ok(Packet::new(Arc::from([
            DrawCommand::Save,
            DrawCommand::Transform(Affine::rotate_about(pivot, 30.deg())),
            fill(rect(10.0, 8.0, 12.0, 12.0), color),
            DrawCommand::Restore,
        ]))?)
    };
    let mut scene = SceneTree::default();
    show_all(
        &mut scene,
        [insert(
            1,
            None,
            0,
            Node::Leaf(Content::Packet(packet(CARD)?)),
        )],
    )?;
    let mut cached = Screen::unscaled()?;
    let mut uncached = Screen::unscaled()?;
    uncached.painter.set_packet_caching(PacketCaching::Disabled);
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());
    let first_pixels = cached.pixels().to_vec();

    show_all(
        &mut scene,
        [Change::SetContent {
            id: SceneNodeId(1),
            content: Content::Packet(packet(LIGHT)?),
        }],
    )?;
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());
    assert_ne!(cached.pixels(), first_pixels.as_slice());
    let stats = cached.painter.render_stats();
    assert_eq!((stats.cache_misses, stats.cache_hits), (2, 0));
    Ok(())
}

#[test]
fn switching_a_node_between_split_and_whole_leaf_packets_misses_both_ways() -> Result<(), TestError>
{
    let pivot = Point::new(Dp::new(16.0), Dp::new(14.0));
    let split = || -> Result<Packet, TestError> {
        Ok(Packet::new(Arc::from([
            DrawCommand::Save,
            DrawCommand::Transform(Affine::rotate_about(pivot, 35.deg())),
            fill(rect(10.0, 8.0, 12.0, 12.0), CARD),
            DrawCommand::Restore,
        ]))?)
    };
    let whole = Packet::new(Arc::from([fill(rect(8.0, 6.0, 14.0, 14.0), LIGHT)]))?;
    assert!(split()?.outer_rigid_transform().is_some());
    assert_eq!(whole.outer_rigid_transform(), None);

    let mut scene = SceneTree::default();
    show_all(
        &mut scene,
        [insert(1, None, 0, Node::Leaf(Content::Packet(split()?)))],
    )?;
    let mut cached = Screen::unscaled()?;
    let mut uncached = Screen::unscaled()?;
    uncached.painter.set_packet_caching(PacketCaching::Disabled);
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());

    show_all(
        &mut scene,
        [Change::SetContent {
            id: SceneNodeId(1),
            content: Content::Packet(whole),
        }],
    )?;
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());

    show_all(
        &mut scene,
        [Change::SetContent {
            id: SceneNodeId(1),
            content: Content::Packet(split()?),
        }],
    )?;
    cached.paint_all(&scene)?;
    uncached.paint_all(&scene)?;
    assert_eq!(cached.pixels(), uncached.pixels());

    let stats = cached.painter.render_stats();
    assert_eq!((stats.cache_misses, stats.cache_hits), (3, 0));
    Ok(())
}

#[test]
fn painting_the_same_icon_across_positions_reuses_cached_path_data_and_mask_key()
-> Result<(), TestError> {
    use lavashell_core::view::frame_into;
    use lavashell_draw::{MaskPrecision, PathMaskSpec, PrimitiveShape};
    use lavashell_test_fixtures::{NoText, WithoutFailures};

    static PLAY_ICON: Icon = Icon {
        grid: Size::new(Dp::new(10.0), Dp::new(10.0)),
        paths: &[IconPath {
            start: Point::new(Dp::new(2.0), Dp::new(1.0)),
            segments: &[
                Segment::Line(Point::new(Dp::new(9.0), Dp::new(5.0))),
                Segment::Line(Point::new(Dp::new(2.0), Dp::new(9.0))),
            ],
            closed: true,
            stroke: Some(1.5),
        }],
    };

    let offset = State::new(Point::new(2.dp(), 3.dp()));
    let read = offset.clone();
    let mut view = View::new(PlatformFacts::default(), move |ui| {
        let at = read.get();
        ui.icon(
            &PLAY_ICON,
            IconOptions {
                size: Some(12.dp()),
                ..IconOptions::default()
            },
            Modifier::new().offset(at.x, at.y).color(LIGHT),
        );
    });
    let viewport = Viewport::new(Size::new(40.dp(), 30.dp()), Density::ONE);
    let mut builder = SceneBuilder::default();
    let mut screen = Screen::unscaled()?;
    screen.painter.set_packet_caching(PacketCaching::Disabled);

    frame_into(&mut view, viewport, &mut NoText, &mut builder).without_failures()?;
    screen.paint_snapshot(&builder.snapshot(), Some(rect(0.0, 0.0, 40.0, 30.0)))?;
    let first_mask = (screen.plan.ops().iter())
        .find_map(|op| match op.shape() {
            PrimitiveShape::Path(path) => PathMaskSpec::of(path, 256, MaskPrecision::Float16),
            _ => None,
        })
        .ok_or(TestError::Missing("first icon path mask"))?;

    offset.set(Point::new(18.dp(), 11.dp()));
    frame_into(&mut view, viewport, &mut NoText, &mut builder).without_failures()?;
    screen.paint_snapshot(&builder.snapshot(), Some(rect(0.0, 0.0, 40.0, 30.0)))?;
    let second_mask = (screen.plan.ops().iter())
        .find_map(|op| match op.shape() {
            PrimitiveShape::Path(path) => PathMaskSpec::of(path, 256, MaskPrecision::Float16),
            _ => None,
        })
        .ok_or(TestError::Missing("second icon path mask"))?;

    assert_eq!(first_mask.key(), second_mask.key());
    assert_ne!(first_mask.origin(), second_mask.origin());
    Ok(())
}
