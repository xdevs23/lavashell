// SPDX-License-Identifier: GPL-3.0-only

use arbitrary::Arbitrary;
use lavashell_core::geometry::{
    FinitePoint, Insets, NonNegativeInsets, NonNegativeSize, Point, Size,
};
use lavashell_core::input_method::{SessionId, TextCommand};
use lavashell_core::keyboard::Key;
use lavashell_core::platform::{ColorScheme, LayoutDirection, ScrollPhysics};
use lavashell_core::preferences::{MotionPreference, TextScaling};
use lavashell_core::units::{Density, Dp, DpPerSecond};
use lavashell_core::view::InputEvent;
use lavashell_hosting_protocol::{
    AllocatedSurface, AttachmentIndex, FormatModifier, GuestList, GuestViewport, HostFacts,
    HostMessage, ListPull, PictureId, SurfaceAnswer, SurfaceLayout, SurfaceOutcome, SurfaceRefusal,
    TextInput,
};
use std::num::NonZeroU32;

#[derive(Arbitrary, Debug)]
pub enum HostMessageSeed {
    Viewport {
        size: [f64; 2],
        density: f64,
        insets: [f64; 4],
    },
    Facts {
        color_scheme: u8,
        reduced_motion: bool,
        text_scale: f64,
        layout_direction: u8,
        fling_speeds: [f64; 2],
        friction: f64,
    },
    Input(InputEventSeed),
    Text {
        session: u64,
        command: TextCommandSeed,
    },
    Pull {
        list: u8,
        count: u32,
    },
    SurfaceAllocated {
        picture: u64,
        handle: u64,
        offset: u64,
        row_stride: u32,
        modifier: u64,
    },
    SurfaceRefused {
        picture: u64,
        refusal: u8,
    },
}

#[derive(Arbitrary, Debug)]
pub enum InputEventSeed {
    Leave,
    WindowFocus(bool),
    Move([f64; 2]),
    Press([f64; 2]),
    Release([f64; 2]),
    Scroll { at: [f64; 2], delta: [f64; 2] },
    Text(String),
    Character { character: char, shift: bool },
}

#[derive(Arbitrary, Debug)]
pub enum TextCommandSeed {
    Commit(String),
    DeleteBackward,
    DeleteSurrounding { before: u32, after: u32 },
    Character(char),
}

fn finite_point([x, y]: [f64; 2]) -> Option<Point> {
    FinitePoint::try_new(Point::new(Dp::new(x), Dp::new(y)))
        .ok()
        .map(FinitePoint::get)
}

impl InputEventSeed {
    fn event(&self) -> Option<InputEvent> {
        Some(match self {
            Self::Leave => InputEvent::Leave,
            Self::WindowFocus(focused) => InputEvent::WindowFocus(*focused),
            Self::Move(at) => InputEvent::Move(finite_point(*at)?),
            Self::Press(at) => InputEvent::Press(finite_point(*at)?),
            Self::Release(at) => InputEvent::Release(finite_point(*at)?),
            Self::Scroll { at, delta } => InputEvent::Scroll {
                at: finite_point(*at)?,
                delta: finite_point(*delta)?,
            },
            Self::Text(text) => InputEvent::Text(text.clone()),
            Self::Character { character, shift } => InputEvent::Key {
                key: Key::Character(*character),
                shift: *shift,
            },
        })
    }
}

impl TextCommandSeed {
    fn command(&self) -> Option<TextCommand> {
        Some(match self {
            Self::Commit(text) => TextCommand::Commit(text.clone()),
            Self::DeleteBackward => TextCommand::DeleteBackward,
            Self::DeleteSurrounding { before, after } => TextCommand::DeleteSurrounding {
                before: usize::try_from(*before).ok()?,
                after: usize::try_from(*after).ok()?,
            },
            Self::Character(character) => TextCommand::Key(Key::Character(*character)),
        })
    }
}

impl HostMessageSeed {
    #[must_use]
    pub fn message(&self) -> Option<HostMessage> {
        Some(match self {
            Self::Viewport {
                size: [width, height],
                density,
                insets: [top, right, bottom, left],
            } => HostMessage::Viewport(GuestViewport {
                size: NonNegativeSize::try_new(Size::new(Dp::new(*width), Dp::new(*height)))
                    .ok()?,
                density: Density::from_scale(*density)?,
                insets: NonNegativeInsets::try_new(Insets {
                    top: Dp::new(*top),
                    right: Dp::new(*right),
                    bottom: Dp::new(*bottom),
                    left: Dp::new(*left),
                })
                .ok()?,
            }),
            Self::Facts {
                color_scheme,
                reduced_motion,
                text_scale,
                layout_direction,
                fling_speeds: [slowest, fastest],
                friction,
            } => HostMessage::Facts(HostFacts {
                color_scheme: *ColorScheme::ALL.get(usize::from(*color_scheme))?,
                motion: if *reduced_motion {
                    MotionPreference::Reduced
                } else {
                    MotionPreference::Full
                },
                text_scaling: TextScaling::linear(*text_scale)?,
                layout_direction: *LayoutDirection::ALL.get(usize::from(*layout_direction))?,
                scroll_physics: ScrollPhysics::new(
                    DpPerSecond::new(*slowest),
                    DpPerSecond::new(*fastest),
                    *friction,
                )
                .ok()?,
            }),
            Self::Input(event) => HostMessage::Input(event.event()?),
            Self::Text { session, command } => HostMessage::Text(TextInput {
                session: SessionId(*session),
                command: command.command()?,
            }),
            Self::Pull { list, count } => HostMessage::Pull(ListPull {
                list: *GuestList::ALL.get(usize::from(*list))?,
                count: *count,
            }),
            Self::SurfaceAllocated {
                picture,
                handle,
                offset,
                row_stride,
                modifier,
            } => HostMessage::PictureSurface(SurfaceAnswer {
                picture: PictureId(*picture),
                outcome: SurfaceOutcome::Allocated(AllocatedSurface {
                    handle: AttachmentIndex(*handle),
                    layout: SurfaceLayout {
                        offset: *offset,
                        row_stride: NonZeroU32::new(*row_stride)?,
                        modifier: FormatModifier(*modifier),
                    },
                }),
            }),
            Self::SurfaceRefused { picture, refusal } => {
                HostMessage::PictureSurface(SurfaceAnswer {
                    picture: PictureId(*picture),
                    outcome: SurfaceOutcome::Refused(
                        *SurfaceRefusal::ALL.get(usize::from(*refusal))?,
                    ),
                })
            }
        })
    }
}
