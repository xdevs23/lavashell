// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use crate::layout_access::LayoutAccess;
use ash::vk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueFamily {
    Device,
    External,
    Foreign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageState {
    pub layout: vk::ImageLayout,
    pub family: QueueFamily,
}

impl QueueFamily {
    const fn outside_index(self) -> Option<u32> {
        match self {
            Self::Device => None,
            Self::External => Some(vk::QUEUE_FAMILY_EXTERNAL),
            Self::Foreign => Some(vk::QUEUE_FAMILY_FOREIGN_EXT),
        }
    }
}

impl ImageState {
    #[must_use]
    pub const fn new(layout: vk::ImageLayout, family: QueueFamily) -> Self {
        Self { layout, family }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Unordered {
    Nothing,
    Reads,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tracked {
    pub(super) state: ImageState,
    pub(super) unordered: Unordered,
}

impl Tracked {
    pub(super) const fn settled(state: ImageState) -> Self {
        Self {
            state,
            unordered: Unordered::Nothing,
        }
    }
}

pub(super) fn transfer_source(current: ImageState) -> ImageState {
    keep_general_or(current, vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
}

pub(super) fn transfer_destination(current: ImageState) -> ImageState {
    keep_general_or(current, vk::ImageLayout::TRANSFER_DST_OPTIMAL)
}

fn keep_general_or(current: ImageState, optimal: vk::ImageLayout) -> ImageState {
    let general =
        current.family == QueueFamily::Device && current.layout == vk::ImageLayout::GENERAL;
    let layout = if general { current.layout } else { optimal };
    ImageState::new(layout, QueueFamily::Device)
}

fn can_hold(layout: vk::ImageLayout) -> bool {
    ![vk::ImageLayout::UNDEFINED, vk::ImageLayout::PREINITIALIZED].contains(&layout)
}

pub(super) fn barriers(
    from: Tracked,
    to: ImageState,
    access: Option<Access>,
    family: u32,
) -> Result<(Vec<vk::ImageMemoryBarrier<'static>>, Tracked), Error> {
    if !can_hold(to.layout) && from.state != to {
        return Err(Error::TargetLayout(to.layout));
    }
    let unordered = match (from.unordered, access) {
        (Unordered::Write, _) | (Unordered::Reads, Some(Access::Write)) => true,
        (Unordered::Nothing | Unordered::Reads, None | Some(Access::Read))
        | (Unordered::Nothing, Some(Access::Write)) => false,
    };
    let (earlier, later) = (
        LayoutAccess::of(from.state.layout),
        LayoutAccess::of(to.layout),
    );
    let layout = (from.state.layout != to.layout || unordered).then(|| {
        barrier(from.state.layout, to.layout)
            .src_access_mask(earlier.writes)
            .dst_access_mask(later.any())
    });
    let outside = (from.state.family.outside_index(), to.family.outside_index());
    let barriers: Vec<_> = match outside {
        (None, None) => layout.into_iter().collect(),
        (Some(_), Some(_)) if from.state.family == to.family && layout.is_none() => Vec::new(),
        (Some(_), Some(_)) => return Err(Error::ExternalTransition),
        (None, Some(outside)) => {
            let release = barrier(to.layout, to.layout)
                .src_queue_family_index(family)
                .dst_queue_family_index(outside)
                .src_access_mask(later.writes);
            layout.into_iter().chain([release]).collect()
        }
        (Some(outside), None) => {
            let acquire = barrier(from.state.layout, from.state.layout)
                .src_queue_family_index(outside)
                .dst_queue_family_index(family)
                .dst_access_mask(earlier.any());
            [acquire].into_iter().chain(layout).collect()
        }
    };
    let before = if barriers.is_empty() {
        from.unordered
    } else {
        Unordered::Nothing
    };
    let unordered = match (before, access) {
        (before, None) => before,
        (Unordered::Nothing | Unordered::Reads, Some(Access::Read)) => Unordered::Reads,
        (_, Some(Access::Write)) | (Unordered::Write, Some(Access::Read)) => Unordered::Write,
    };
    Ok((
        barriers,
        Tracked {
            state: to,
            unordered,
        },
    ))
}

fn barrier(old: vk::ImageLayout, new: vk::ImageLayout) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .old_layout(old)
        .new_layout(new)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAMILY: u32 = 3;

    fn state(layout: vk::ImageLayout, family: QueueFamily) -> ImageState {
        ImageState::new(layout, family)
    }

    fn transition(
        from: ImageState,
        to: ImageState,
    ) -> Result<Vec<vk::ImageMemoryBarrier<'static>>, Error> {
        barriers(Tracked::settled(from), to, None, FAMILY).map(|(barriers, _)| barriers)
    }

    fn summary(
        barriers: &[vk::ImageMemoryBarrier],
    ) -> Vec<(vk::ImageLayout, vk::ImageLayout, u32, u32)> {
        (barriers.iter())
            .map(|b| {
                (
                    b.old_layout,
                    b.new_layout,
                    b.src_queue_family_index,
                    b.dst_queue_family_index,
                )
            })
            .collect()
    }

    #[test]
    fn an_unchanged_state_needs_no_barrier() -> Result<(), Error> {
        let general = state(vk::ImageLayout::GENERAL, QueueFamily::Device);
        assert!(transition(general, general)?.is_empty());
        Ok(())
    }

    #[test]
    fn a_layout_change_on_the_queue_keeps_the_owner() -> Result<(), Error> {
        let from = state(vk::ImageLayout::UNDEFINED, QueueFamily::Device);
        let to = state(vk::ImageLayout::TRANSFER_DST_OPTIMAL, QueueFamily::Device);
        let ignored = vk::QUEUE_FAMILY_IGNORED;
        assert_eq!(
            summary(&transition(from, to)?),
            [(
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                ignored,
                ignored
            )]
        );
        Ok(())
    }

    #[test]
    fn a_release_changes_the_layout_first_and_hands_over_in_the_new_layout() -> Result<(), Error> {
        let from = state(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, QueueFamily::Device);
        let to = state(vk::ImageLayout::GENERAL, QueueFamily::External);
        let ignored = vk::QUEUE_FAMILY_IGNORED;
        assert_eq!(
            summary(&transition(from, to)?),
            [
                (
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    vk::ImageLayout::GENERAL,
                    ignored,
                    ignored
                ),
                (
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::GENERAL,
                    FAMILY,
                    vk::QUEUE_FAMILY_EXTERNAL
                ),
            ]
        );
        Ok(())
    }

    #[test]
    fn an_acquire_takes_over_in_the_source_layout_then_changes_the_layout() -> Result<(), Error> {
        let from = state(vk::ImageLayout::GENERAL, QueueFamily::External);
        let to = state(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, QueueFamily::Device);
        let ignored = vk::QUEUE_FAMILY_IGNORED;
        assert_eq!(
            summary(&transition(from, to)?),
            [
                (
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::GENERAL,
                    vk::QUEUE_FAMILY_EXTERNAL,
                    FAMILY
                ),
                (
                    vk::ImageLayout::GENERAL,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    ignored,
                    ignored
                ),
            ]
        );
        Ok(())
    }

    #[test]
    fn an_image_outside_the_queue_cannot_change_its_layout() {
        let from = state(vk::ImageLayout::GENERAL, QueueFamily::External);
        let to = state(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, QueueFamily::External);
        assert!(matches!(
            transition(from, to),
            Err(Error::ExternalTransition)
        ));
    }

    #[test]
    fn no_image_moves_into_an_undefined_layout() {
        let from = state(vk::ImageLayout::GENERAL, QueueFamily::Device);
        let to = state(vk::ImageLayout::UNDEFINED, QueueFamily::Device);
        assert!(matches!(
            transition(from, to),
            Err(Error::TargetLayout(vk::ImageLayout::UNDEFINED))
        ));
    }

    #[test]
    fn a_write_after_a_write_in_the_same_layout_waits_behind_a_barrier() -> Result<(), Error> {
        let general = state(vk::ImageLayout::GENERAL, QueueFamily::Device);
        let (first, written) = barriers(
            Tracked::settled(general),
            general,
            Some(Access::Write),
            FAMILY,
        )?;
        assert!(first.is_empty());
        let (second, written_again) = barriers(written, general, Some(Access::Write), FAMILY)?;
        let ignored = vk::QUEUE_FAMILY_IGNORED;
        assert_eq!(
            summary(&second),
            [(
                vk::ImageLayout::GENERAL,
                vk::ImageLayout::GENERAL,
                ignored,
                ignored
            )]
        );
        assert_eq!(written_again.unordered, Unordered::Write);
        Ok(())
    }

    #[test]
    fn reads_in_the_same_layout_need_no_barrier_until_a_write_follows() -> Result<(), Error> {
        let sampled = state(
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            QueueFamily::Device,
        );
        let (first, read) = barriers(
            Tracked::settled(sampled),
            sampled,
            Some(Access::Read),
            FAMILY,
        )?;
        let (second, read_again) = barriers(read, sampled, Some(Access::Read), FAMILY)?;
        assert!(first.is_empty() && second.is_empty());
        assert_eq!(read_again.unordered, Unordered::Reads);
        let general = state(vk::ImageLayout::GENERAL, QueueFamily::Device);
        let (moved, _state_after_the_write_is_not_under_test) =
            barriers(read_again, general, Some(Access::Write), FAMILY)?;
        assert_eq!(moved.len(), 1);
        Ok(())
    }

    #[test]
    fn a_transfer_keeps_the_general_layout_and_otherwise_takes_the_optimal_one() {
        let general = state(vk::ImageLayout::GENERAL, QueueFamily::Device);
        let sampled = state(
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            QueueFamily::Device,
        );
        let released = state(vk::ImageLayout::GENERAL, QueueFamily::External);
        assert_eq!(transfer_source(general), general);
        assert_eq!(
            transfer_destination(sampled),
            state(vk::ImageLayout::TRANSFER_DST_OPTIMAL, QueueFamily::Device)
        );
        assert_eq!(
            transfer_source(released),
            state(vk::ImageLayout::TRANSFER_SRC_OPTIMAL, QueueFamily::Device)
        );
    }

    fn access_masks(
        barriers: &[vk::ImageMemoryBarrier],
    ) -> Vec<(vk::AccessFlags, vk::AccessFlags)> {
        (barriers.iter())
            .map(|b| (b.src_access_mask, b.dst_access_mask))
            .collect()
    }

    #[test]
    fn a_sampled_read_after_drawing_makes_the_attachment_writes_visible_to_shader_reads()
    -> Result<(), Error> {
        let drawn = Tracked {
            state: state(
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                QueueFamily::Device,
            ),
            unordered: Unordered::Write,
        };
        let sampled = state(
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            QueueFamily::Device,
        );
        let (moved, _sampled_state_is_not_under_test) =
            barriers(drawn, sampled, Some(Access::Read), FAMILY)?;
        assert_eq!(
            access_masks(&moved),
            [(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                vk::AccessFlags::SHADER_READ
            )]
        );
        Ok(())
    }

    #[test]
    fn drawing_after_a_sampled_read_waits_without_making_writes_available() -> Result<(), Error> {
        let sampled = state(
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            QueueFamily::Device,
        );
        let drawn = state(
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            QueueFamily::Device,
        );
        let attachment_access =
            vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE;
        assert_eq!(
            access_masks(&transition(sampled, drawn)?),
            [(vk::AccessFlags::empty(), attachment_access)]
        );
        Ok(())
    }

    #[test]
    fn a_release_after_a_transfer_makes_the_transfer_writes_available() -> Result<(), Error> {
        let written = state(vk::ImageLayout::TRANSFER_DST_OPTIMAL, QueueFamily::Device);
        let released = state(vk::ImageLayout::GENERAL, QueueFamily::External);
        let masks = access_masks(&transition(written, released)?);
        assert_eq!(masks.len(), 2, "a layout change and a release: {masks:?}");
        let ((layout_src, layout_dst), (release_src, _release_has_no_later_access)) =
            (masks[0], masks[1]);
        assert_eq!(layout_src, vk::AccessFlags::TRANSFER_WRITE);
        assert!(layout_dst.contains(vk::AccessFlags::SHADER_READ | vk::AccessFlags::TRANSFER_READ));
        assert!(release_src.contains(vk::AccessFlags::TRANSFER_WRITE));
        Ok(())
    }

    #[test]
    fn no_barrier_names_a_memory_wide_access() -> Result<(), Error> {
        let layouts = [
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::GENERAL,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        ];
        let memory_wide = vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE;
        for from in layouts {
            for to in layouts
                .into_iter()
                .filter(|to| *to != vk::ImageLayout::UNDEFINED)
            {
                let device = (
                    state(from, QueueFamily::Device),
                    state(to, QueueFamily::Device),
                );
                let released = state(to, QueueFamily::External);
                for (from, to) in [device, (device.0, released)] {
                    for (src, dst) in access_masks(&transition(from, to)?) {
                        assert!(
                            !(src | dst).intersects(memory_wide),
                            "{from:?} to {to:?} names {src:?} and {dst:?}"
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
