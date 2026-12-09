// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::window_rect::WindowRect;
use lavashell_enum_values::enum_with_values;
use std::collections::BTreeSet;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessibleView {
    Host,
    Virtual(i32),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FocusKind {
        Input,
        Accessibility,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeClass {
    View,
    ViewGroup,
    TextView,
    EditText,
    Button,
    CheckBox,
    RadioButton,
    Switch,
    SeekBar,
    ProgressBar,
    ImageView,
    ListView,
    GridView,
    ScrollView,
    HorizontalScrollView,
    Spinner,
    TabWidget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccessibleState {
    Focusable,
    Focused,
    AccessibilityFocused,
    Checkable,
    Checked,
    Selected,
    Disabled,
    Editable,
    Password,
    Heading,
    Multiline,
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum AccessibleActionKind {
        Click,
        LongClick,
        Focus,
        ClearFocus,
        AccessibilityFocus,
        ClearAccessibilityFocus,
        ScrollForward,
        ScrollBackward,
        Expand,
        Collapse,
        SetText,
        SetSelection,
        ShowOnScreen,
        SetProgress,
    }

    pub const ALL;
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccessibleAction {
    Click,
    LongClick,
    Focus,
    ClearFocus,
    AccessibilityFocus,
    ClearAccessibilityFocus,
    ScrollForward,
    ScrollBackward,
    Expand,
    Collapse,
    SetText(String),
    SetSelection(Range<u32>),
    ShowOnScreen,
    SetProgress(f64),
}

impl AccessibleAction {
    #[must_use]
    pub fn kind(&self) -> AccessibleActionKind {
        match self {
            Self::Click => AccessibleActionKind::Click,
            Self::LongClick => AccessibleActionKind::LongClick,
            Self::Focus => AccessibleActionKind::Focus,
            Self::ClearFocus => AccessibleActionKind::ClearFocus,
            Self::AccessibilityFocus => AccessibleActionKind::AccessibilityFocus,
            Self::ClearAccessibilityFocus => AccessibleActionKind::ClearAccessibilityFocus,
            Self::ScrollForward => AccessibleActionKind::ScrollForward,
            Self::ScrollBackward => AccessibleActionKind::ScrollBackward,
            Self::Expand => AccessibleActionKind::Expand,
            Self::Collapse => AccessibleActionKind::Collapse,
            Self::SetText(_) => AccessibleActionKind::SetText,
            Self::SetSelection(_) => AccessibleActionKind::SetSelection,
            Self::ShowOnScreen => AccessibleActionKind::ShowOnScreen,
            Self::SetProgress(_) => AccessibleActionKind::SetProgress,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessibleActionOutcome {
    Requested,
    AccessibilityFocusMoved,
    UnknownView,
    NotOffered,
    UnusableArguments,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeValue {
    pub min: f64,
    pub max: f64,
    pub current: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveRegion {
    Off,
    Polite,
    Assertive,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessibleNode {
    pub view: AccessibleView,
    pub parent: Option<AccessibleView>,
    pub children: Vec<AccessibleView>,
    pub bounds: Option<WindowRect>,
    pub class: NodeClass,
    pub text: Option<String>,
    pub content_description: Option<String>,
    pub hint: Option<String>,
    pub states: BTreeSet<AccessibleState>,
    pub actions: BTreeSet<AccessibleActionKind>,
    pub utf16_selection: Option<Range<u32>>,
    pub range: Option<RangeValue>,
    pub live_region: LiveRegion,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessibleChange {
    ContentChanged(AccessibleView),
    Focused(AccessibleView),
    AccessibilityFocused(AccessibleView),
    AccessibilityFocusCleared(AccessibleView),
    TextChanged {
        view: AccessibleView,
        before: String,
        text: String,
        utf16_start: u32,
        utf16_removed: u32,
        utf16_added: u32,
    },
    SelectionChanged {
        view: AccessibleView,
        text: String,
        utf16_selection: Range<u32>,
    },
    HoverEntered(AccessibleView),
    HoverExited(AccessibleView),
}

pub trait AccessibilityEventSink: Send {
    fn send(&self, changes: Vec<AccessibleChange>);
}
