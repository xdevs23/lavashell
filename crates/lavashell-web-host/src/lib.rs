// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod aria;
mod cursor;
mod default_action;
mod display;
mod host;
mod key;
mod overlay;
mod pointer;
mod preferences;
mod schedule;
#[cfg(test)]
mod test_error;
mod text_input;
mod timing;
mod wheel;

pub use aria::{
    AriaAction, AriaActionKind, AriaChildPlacement, AriaIdScope, AriaMutation, AriaNodeId,
    ValueRange, aria_bool, aria_number, plan_child_placement,
};
pub use default_action::DefaultAction;
pub use display::{CanvasLayout, UnusableLayout};
pub use host::{BrowserCommand, DomEventHandling, HostOutput, WebHost, WebHostError};
pub use key::{KeyPhase, KeyboardInput, KeyboardModifier, KeyboardModifiers, ShortcutModifier};
pub use overlay::{
    AnchorCanvas, CssEdges, CssPoint, CssRect, CssSize, FixedContainingBlock, LinearTransform2d,
    place_canvas_rect,
};
pub use pointer::{PointerInput, PointerPhase, PointerSample, PointerType, UnknownPointerType};
pub use preferences::{MediaQuery, MediaQueryMatches};
pub use schedule::{DrainPlan, TurnQueue, TurnRest, timeout_milliseconds};
pub use text_input::{
    InputType, SelectionDirection, TextareaAttributes, TextareaCommand, TextareaEvent,
    TextareaState, UnhandledInputType, UnknownSelectionDirection, place_input_anchor,
};
pub use timing::DomTimestamp;
pub use wheel::{DeltaMode, UnknownDeltaMode, WheelInput};
