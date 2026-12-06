// SPDX-License-Identifier: GPL-3.0-only

use arbitrary::Arbitrary;
use lavashell_core::accessibility::{
    AccessibleNode, AccessibleState, ActionKinds, LiveRegion, Relations, Role,
};
use lavashell_core::geometry::{FiniteRect, NonNegativeSize, Rect, Size};
use lavashell_core::image::PixelFormat;
use lavashell_core::input_method::{FieldPresses, FieldText, SessionId, TextHints, TextSession};
use lavashell_core::scene::tree::{
    Change, Content, Group, Node, Packet, SceneNodeId, Slot, SlotChange,
};
use lavashell_core::ui::NodeId;
use lavashell_core::units::Dp;
use lavashell_core::view::Cursor;
use lavashell_core::window::ResizeEdge;
use lavashell_hosting_protocol::{
    AccessibilityChange, AttachmentIndex, DrawnPicture, FocusRequest, GuestMessage, PictureId,
    PicturePlacement, SceneElement, SurfaceRequest, SurfaceSize, UpdateBase,
};
use std::num::NonZeroU32;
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
    RequestPictureSurface {
        picture: u64,
        width: u32,
        height: u32,
        format: u8,
    },
    PictureDrawn {
        picture: u64,
        fence: Option<u64>,
    },
    ReleasePicture(u64),
    Cursor(u8),
    TextSession(Option<TextSessionSeed>),
    Focus(u8),
    PreferredSize {
        width: f64,
        height: f64,
    },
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
    ShowPicture {
        leaf: u64,
        picture: u64,
        destination: [f64; 4],
        frame: [f64; 4],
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

impl GuestMessageSeed {
    #[must_use]
    pub fn message(&self) -> Option<GuestMessage> {
        Some(match self {
            Self::RequestPictureSurface {
                picture,
                width,
                height,
                format,
            } => GuestMessage::RequestPictureSurface(SurfaceRequest {
                picture: PictureId(*picture),
                size: SurfaceSize {
                    width: NonZeroU32::new(*width)?,
                    height: NonZeroU32::new(*height)?,
                },
                format: *PixelFormat::ALL.get(usize::from(*format))?,
            }),
            Self::PictureDrawn { picture, fence } => GuestMessage::PictureDrawn(DrawnPicture {
                picture: PictureId(*picture),
                fence: fence.map(AttachmentIndex),
            }),
            Self::ReleasePicture(picture) => GuestMessage::ReleasePicture(PictureId(*picture)),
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
            Self::ShowPicture {
                leaf,
                picture,
                destination,
                frame,
            } => SceneElement::ShowPicture(PicturePlacement {
                leaf: SceneNodeId(*leaf),
                picture: PictureId(*picture),
                destination: finite_rect(*destination)?,
                frame: finite_rect(*frame)?,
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
