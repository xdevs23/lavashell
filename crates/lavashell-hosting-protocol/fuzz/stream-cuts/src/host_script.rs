// SPDX-License-Identifier: GPL-3.0-only

use crate::surface_seeds::{DurationSeed, NextAttachment, refresh_target};
use arbitrary::Arbitrary;
use lavashell_core::accessibility::{AccessibilityAction, ActionRequest};
use lavashell_core::geometry::{
    FinitePoint, Insets, NonNegativeInsets, NonNegativeSize, Point, Size,
};
use lavashell_core::input_method::{SessionId, TextCommand};
use lavashell_core::keyboard::Key;
use lavashell_core::platform::{ColorScheme, LayoutDirection, ScrollPhysics};
use lavashell_core::preferences::{ContrastPreference, MotionPreference, TextScaling};
use lavashell_core::ui::NodeId;
use lavashell_core::units::{Density, Dp, DpPerSecond};
use lavashell_core::view::InputEvent;
use lavashell_hosting_protocol::{
    AccessibilityControl, FormatModifier, ForwardedInput, FrameDue, FrameSequence, GuestList,
    GuestViewport, HandedBuffer, HandedSurface, HostFacts, HostMessage, InputSequence, ListPull,
    NonEmptyList, PlaneLayout, Presented, Released, SurfaceAnswer, SurfaceId, SurfaceOutcome,
    SurfaceRefusal, TextInput,
};
use std::num::NonZeroU32;

#[derive(Arbitrary, Debug)]
pub struct HostFactsSeed {
    color_scheme: u8,
    reduced_motion: bool,
    text_scale: f64,
    layout_direction: u8,
    fling_speeds: [f64; 2],
    friction: f64,
    more_contrast: bool,
    reduced_transparency: bool,
}

#[derive(Arbitrary, Debug)]
pub enum HostMessageSeed {
    Viewport {
        size: [f64; 2],
        density: f64,
        insets: [f64; 4],
    },
    Facts(HostFactsSeed),
    Input {
        sequence: u64,
        event: InputEventSeed,
    },
    Text {
        session: u64,
        command: TextCommandSeed,
    },
    Pull {
        list: u8,
        count: u32,
    },
    SurfaceHanded {
        surface: u64,
        handed: HandedSurfaceSeed,
    },
    SurfaceRefused {
        surface: u64,
        refusal: u8,
    },
    SurfaceLost {
        surface: u64,
    },
    Released {
        surface: u64,
        buffer: u8,
        after: bool,
    },
    FrameDue {
        surface: Option<u64>,
        presentation: DurationSeed,
        refresh: Option<DurationSeed>,
        sequence: u64,
    },
    Presented {
        surface: Option<u64>,
        sequence: Option<u64>,
        at: DurationSeed,
        refresh: Option<DurationSeed>,
    },
    AccessibilityActivate,
    AccessibilityDeactivate,
    AccessibilityAction {
        target: u64,
        focus: bool,
    },
}

#[derive(Arbitrary, Debug)]
pub enum HandedSurfaceSeed {
    Buffers {
        modifier: u64,
        buffers: Vec<Vec<PlaneSeed>>,
    },
    Queue,
}

#[derive(Arbitrary, Clone, Copy, Debug)]
pub struct PlaneSeed {
    offset: u64,
    row_stride: u32,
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
    SetSelection { cursor: u32, anchor: u32 },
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
            Self::SetSelection { cursor, anchor } => TextCommand::SetSelection {
                cursor: usize::try_from(*cursor).ok()?,
                anchor: usize::try_from(*anchor).ok()?,
            },
            Self::Character(character) => TextCommand::Key(Key::Character(*character)),
        })
    }
}

impl PlaneSeed {
    fn plane(self) -> Option<PlaneLayout> {
        Some(PlaneLayout {
            offset: self.offset,
            row_stride: NonZeroU32::new(self.row_stride)?,
        })
    }
}

impl HandedSurfaceSeed {
    fn handed(&self, next: NextAttachment) -> Option<HandedSurface> {
        Some(match self {
            Self::Buffers { modifier, buffers } => HandedSurface::Buffers {
                modifier: FormatModifier(*modifier),
                buffers: NonEmptyList::try_new(
                    (buffers.iter().enumerate())
                        .map(|(index, planes)| {
                            Some(HandedBuffer {
                                memory: next.plus(index)?,
                                planes: NonEmptyList::try_new(
                                    (planes.iter().copied())
                                        .map(PlaneSeed::plane)
                                        .collect::<Option<Vec<_>>>()?,
                                )
                                .ok()?,
                            })
                        })
                        .collect::<Option<Vec<_>>>()?,
                )
                .ok()?,
            },
            Self::Queue => HandedSurface::Queue,
        })
    }
}

impl HostFactsSeed {
    fn facts(&self) -> Option<HostFacts> {
        let [slowest, fastest] = self.fling_speeds;
        Some(HostFacts {
            color_scheme: *ColorScheme::ALL.get(usize::from(self.color_scheme))?,
            motion: if self.reduced_motion {
                MotionPreference::Reduced
            } else {
                MotionPreference::Full
            },
            text_scaling: TextScaling::linear(self.text_scale)?,
            layout_direction: *LayoutDirection::ALL.get(usize::from(self.layout_direction))?,
            scroll_physics: ScrollPhysics::new(
                DpPerSecond::new(slowest),
                DpPerSecond::new(fastest),
                self.friction,
            )
            .ok()?,
            contrast: if self.more_contrast {
                ContrastPreference::More
            } else {
                ContrastPreference::NoPreference
            },
            reduced_transparency: self.reduced_transparency,
        })
    }
}

impl HostMessageSeed {
    pub(crate) fn message(&self, next: NextAttachment) -> Option<HostMessage> {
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
            Self::Facts(facts) => HostMessage::Facts(facts.facts()?),
            Self::Input { sequence, event } => HostMessage::Input(ForwardedInput {
                sequence: InputSequence(*sequence),
                event: event.event()?,
            }),
            Self::Text { session, command } => HostMessage::Text(TextInput {
                session: SessionId(*session),
                command: command.command()?,
            }),
            Self::Pull { list, count } => HostMessage::Pull(ListPull {
                list: *GuestList::ALL.get(usize::from(*list))?,
                count: *count,
            }),
            Self::SurfaceHanded { surface, handed } => HostMessage::Surface(SurfaceAnswer {
                surface: SurfaceId(*surface),
                outcome: SurfaceOutcome::Handed(handed.handed(next)?),
            }),
            Self::SurfaceRefused { surface, refusal } => HostMessage::Surface(SurfaceAnswer {
                surface: SurfaceId(*surface),
                outcome: SurfaceOutcome::Refused(*SurfaceRefusal::ALL.get(usize::from(*refusal))?),
            }),
            Self::SurfaceLost { surface } => HostMessage::SurfaceLost(SurfaceId(*surface)),
            Self::Released {
                surface,
                buffer,
                after,
            } => HostMessage::Released(Released {
                surface: SurfaceId(*surface),
                buffer: *buffer,
                after: after.then_some(next.0),
            }),
            Self::FrameDue {
                surface,
                presentation,
                refresh,
                sequence,
            } => HostMessage::FrameDue(FrameDue {
                target: refresh_target(*surface),
                presentation: presentation.instant()?,
                refresh: match refresh {
                    Some(refresh) => Some(refresh.non_zero()?),
                    None => None,
                },
                sequence: FrameSequence(*sequence),
            }),
            Self::Presented {
                surface,
                sequence,
                at,
                refresh,
            } => HostMessage::Presented(Presented {
                target: refresh_target(*surface),
                sequence: sequence.map(FrameSequence),
                at: at.instant()?,
                refresh: match refresh {
                    Some(refresh) => Some(refresh.non_zero()?),
                    None => None,
                },
            }),
            Self::AccessibilityActivate => {
                HostMessage::Accessibility(AccessibilityControl::Activate)
            }
            Self::AccessibilityDeactivate => {
                HostMessage::Accessibility(AccessibilityControl::Deactivate)
            }
            Self::AccessibilityAction { target, focus } => {
                HostMessage::Accessibility(AccessibilityControl::Action(ActionRequest {
                    target: NodeId(*target),
                    action: if *focus {
                        AccessibilityAction::Focus
                    } else {
                        AccessibilityAction::Activate
                    },
                }))
            }
        })
    }
}
