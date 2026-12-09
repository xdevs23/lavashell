// SPDX-License-Identifier: GPL-3.0-only

use crate::surface_seeds::{
    ColorSeed, DurationSeed, FormatSeed, NextAttachment, PixelsSeed, RefreshSeed, primaries,
    refresh_target, transfer,
};
use arbitrary::Arbitrary;
use lavashell_core::accessibility::{
    AccessibleNode, AccessibleState, ActionKinds, LiveRegion, Relations, Role,
};
use lavashell_core::geometry::{FinitePoint, FiniteRect, NonNegativeSize, Point, Rect, Size};
use lavashell_core::input_method::{FieldPresses, FieldText, SessionId, TextHints, TextSession};
use lavashell_core::scene::tree::{
    Change, Content, Group, Node, Packet, SceneNodeId, Slot, SlotChange,
};
use lavashell_core::ui::NodeId;
use lavashell_core::units::Dp;
use lavashell_core::view::{Cursor, InputAnswer};
use lavashell_core::window::ResizeEdge;
use lavashell_hosting_protocol::{
    AccessibilityChange, FocusRequest, FormatModifier, FrameSequence, GuestDevice, GuestMessage,
    InputSequence, InputVerdict, Present, PresentTiming, RecolorSurface, RefreshSetting,
    SceneElement, SupportedFormat, SupportedFormats, SurfaceAccess, SurfaceId, SurfacePlacement,
    SurfaceRequest, SurfaceSize, UpdateBase,
};
use std::num::{NonZeroU8, NonZeroU32};
use std::sync::Arc;

#[derive(Arbitrary, Debug)]
pub enum GuestStep {
    Message(GuestMessageSeed),
    ReplaceScene {
        base: Option<u8>,
        elements: Vec<SceneElementSeed>,
    },
    ReplaceAccessibility {
        base: Option<u8>,
        changes: Vec<AccessibilityChangeSeed>,
    },
    PullScene(u32),
    PullAccessibility(u32),
}

#[derive(Arbitrary, Debug)]
pub enum GuestMessageSeed {
    Device {
        render_node: Option<u64>,
        formats: Vec<(FormatSeed, Vec<u64>)>,
    },
    RequestSurface {
        surface: u64,
        width: u32,
        height: u32,
        pixels: PixelsSeed,
        primaries: u8,
        transfer: u8,
        access: u8,
        buffers: u8,
        refresh: RefreshSeed,
    },
    SetRefresh {
        surface: Option<u64>,
        refresh: RefreshSeed,
    },
    Present {
        surface: u64,
        buffer: u8,
        ready: bool,
        timing: PresentTimingSeed,
    },
    RecolorSurface {
        surface: u64,
        color: ColorSeed,
    },
    DestroySurface(u64),
    InputVerdict {
        sequence: u64,
        outcome: u8,
    },
    Cursor(u8),
    TextSession(Option<TextSessionSeed>),
    Focus(u8),
    PreferredSize {
        width: f64,
        height: f64,
    },
}

#[derive(Arbitrary, Debug)]
pub enum PresentTimingSeed {
    Due(u64),
    At(DurationSeed),
    Now,
}

#[derive(Arbitrary, Debug)]
pub struct TextSessionSeed {
    id: u64,
    presses: u64,
    multiline: bool,
    protected: bool,
    caret: Option<[f64; 4]>,
}

#[derive(Arbitrary, Debug)]
pub enum SceneElementSeed {
    InsertLeaf {
        id: u64,
        parent: Option<u64>,
        index: u32,
    },
    InsertGroup {
        id: u64,
        parent: Option<u64>,
        index: u32,
    },
    Remove(u64),
    Move {
        id: u64,
        parent: Option<u64>,
        index: u32,
    },
    Fade {
        id: u64,
        opacity: f64,
    },
    ShowSurface {
        leaf: u64,
        surface: u64,
        origin: [f64; 2],
    },
}

#[derive(Arbitrary, Debug)]
pub enum AccessibilityChangeSeed {
    Remove(u64),
    NameButton {
        id: u64,
        name: String,
        bounds: [f64; 4],
    },
}

pub(crate) fn update_base(
    revisions_back_from_newest: Option<u8>,
    next_revision: u64,
) -> UpdateBase<u64> {
    revisions_back_from_newest.map_or(UpdateBase::Empty, |back| {
        UpdateBase::Previous(next_revision.wrapping_sub(1).wrapping_sub(u64::from(back)))
    })
}

fn cursor(shape: u8) -> Option<Cursor> {
    [Cursor::Default, Cursor::Pointer, Cursor::Text]
        .into_iter()
        .chain(ResizeEdge::ALL.map(Cursor::Resize))
        .nth(usize::from(shape))
}

fn rect([x, y, width, height]: [f64; 4]) -> Rect {
    Rect::new(Dp::new(x), Dp::new(y), Dp::new(width), Dp::new(height))
}

fn finite_rect(sides: [f64; 4]) -> Option<FiniteRect> {
    FiniteRect::try_new(rect(sides)).ok()
}

impl TextSessionSeed {
    fn session(&self) -> Option<TextSession> {
        Some(TextSession {
            id: SessionId(self.id),
            presses: FieldPresses(self.presses),
            hints: TextHints::default(),
            multiline: self.multiline,
            text: if self.protected {
                FieldText::Protected
            } else {
                FieldText::Unknown
            },
            caret_rect: match self.caret {
                Some(caret) => Some(finite_rect(caret)?.get()),
                None => None,
            },
        })
    }
}

impl PresentTimingSeed {
    fn timing(&self) -> Option<PresentTiming> {
        Some(match self {
            Self::Due(sequence) => PresentTiming::Due(FrameSequence(*sequence)),
            Self::At(instant) => PresentTiming::At(instant.instant()?),
            Self::Now => PresentTiming::Now,
        })
    }
}

impl GuestMessageSeed {
    pub(crate) fn message(&self, next: NextAttachment) -> Option<GuestMessage> {
        Some(match self {
            Self::Device {
                render_node,
                formats,
            } => GuestMessage::Device(GuestDevice {
                render_node: *render_node,
                formats: SupportedFormats::try_new(
                    (formats.iter())
                        .map(|(format, modifiers)| {
                            Some(SupportedFormat {
                                format: format.format()?,
                                modifiers: modifiers.iter().copied().map(FormatModifier).collect(),
                            })
                        })
                        .collect::<Option<Vec<_>>>()?,
                )
                .ok()?,
            }),
            Self::RequestSurface {
                surface,
                width,
                height,
                pixels,
                primaries: primaries_seed,
                transfer: transfer_seed,
                access,
                buffers,
                refresh,
            } => GuestMessage::RequestSurface(SurfaceRequest {
                surface: SurfaceId(*surface),
                size: SurfaceSize {
                    width: NonZeroU32::new(*width)?,
                    height: NonZeroU32::new(*height)?,
                },
                pixels: pixels.pixels()?,
                primaries: primaries(*primaries_seed)?,
                transfer: transfer(*transfer_seed)?,
                access: *SurfaceAccess::ALL.get(usize::from(*access))?,
                buffers: NonZeroU8::new(*buffers)?,
                refresh: refresh.refresh()?,
            }),
            Self::SetRefresh { surface, refresh } => GuestMessage::SetRefresh(RefreshSetting {
                target: refresh_target(*surface),
                refresh: refresh.refresh()?,
            }),
            Self::Present {
                surface,
                buffer,
                ready,
                timing,
            } => GuestMessage::Present(Present {
                surface: SurfaceId(*surface),
                buffer: *buffer,
                ready: ready.then_some(next.0),
                timing: timing.timing()?,
            }),
            Self::RecolorSurface { surface, color } => {
                GuestMessage::RecolorSurface(RecolorSurface {
                    surface: SurfaceId(*surface),
                    color: color.color()?,
                })
            }
            Self::DestroySurface(surface) => GuestMessage::DestroySurface(SurfaceId(*surface)),
            Self::InputVerdict { sequence, outcome } => GuestMessage::InputVerdict(InputVerdict {
                sequence: InputSequence(*sequence),
                outcome: *InputAnswer::ALL.get(usize::from(*outcome))?,
            }),
            Self::Cursor(shape) => GuestMessage::Cursor(cursor(*shape)?),
            Self::TextSession(session) => GuestMessage::TextSession(match session {
                Some(session) => Some(session.session()?),
                None => None,
            }),
            Self::Focus(request) => {
                GuestMessage::Focus(*FocusRequest::ALL.get(usize::from(*request))?)
            }
            Self::PreferredSize { width, height } => GuestMessage::PreferredSize(
                NonNegativeSize::try_new(Size::new(Dp::new(*width), Dp::new(*height))).ok()?,
            ),
        })
    }
}

impl SceneElementSeed {
    #[must_use]
    pub fn element(&self) -> Option<SceneElement> {
        Some(match self {
            Self::InsertLeaf { id, parent, index } => SceneElement::Change(Change::Insert {
                id: SceneNodeId(*id),
                parent: parent.map(SceneNodeId),
                index: *index,
                node: Node::Leaf(Content::Packet(Packet::new(Arc::from([])).ok()?)),
            }),
            Self::InsertGroup { id, parent, index } => SceneElement::Change(Change::Insert {
                id: SceneNodeId(*id),
                parent: parent.map(SceneNodeId),
                index: *index,
                node: Node::Group(Group::default()),
            }),
            Self::Remove(id) => SceneElement::Change(Change::Remove {
                id: SceneNodeId(*id),
            }),
            Self::Move { id, parent, index } => SceneElement::Change(Change::Move {
                id: SceneNodeId(*id),
                parent: parent.map(SceneNodeId),
                index: *index,
            }),
            Self::Fade { id, opacity } => SceneElement::Change(Change::SetSlot {
                id: SceneNodeId(*id),
                slot: SlotChange::Opacity(Slot::Value(opacity.is_finite().then_some(*opacity)?)),
            }),
            Self::ShowSurface {
                leaf,
                surface,
                origin: [x, y],
            } => SceneElement::ShowSurface(SurfacePlacement {
                leaf: SceneNodeId(*leaf),
                surface: SurfaceId(*surface),
                origin: FinitePoint::try_new(Point::new(Dp::new(*x), Dp::new(*y))).ok()?,
            }),
        })
    }
}

impl AccessibilityChangeSeed {
    #[must_use]
    pub fn change(&self) -> Option<AccessibilityChange> {
        Some(match self {
            Self::Remove(id) => AccessibilityChange::Remove(NodeId(*id)),
            Self::NameButton { id, name, bounds } => {
                AccessibilityChange::Set(Box::new(AccessibleNode {
                    id: NodeId(*id),
                    role: Role::Button,
                    heading_level: None,
                    name: Some(name.clone()),
                    description: None,
                    value: None,
                    bounds: finite_rect(*bounds)?.get(),
                    visible_bounds: None,
                    children: Vec::new(),
                    state: AccessibleState::default(),
                    actions: ActionKinds::default(),
                    relations: Relations::default(),
                    live: LiveRegion::default(),
                    range: None,
                    collection: None,
                    item: None,
                    text: None,
                }))
            }
        })
    }
}
