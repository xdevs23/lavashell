// SPDX-License-Identifier: GPL-3.0-only
use super::node_actions::{ScrollAxis, offered_actions, scroll_axis};
use super::virtual_views::VirtualViews;
use crate::accessibility::{
    AccessibleNode, AccessibleState, AccessibleView, LiveRegion, NodeClass, RangeValue,
};
use crate::host::AospError;
use crate::input::ShownSurface;
use accesskit::{Action, Live, Role, Toggled};
use accesskit_consumer::{
    FilterResult, NodeRef, TreeState, common_filter, common_filter_with_root_exception,
};
use lavashell_core::geometry::Rect;
use lavashell_core::units::Dp;
use std::collections::BTreeSet;
use std::ops::Range;

pub(super) struct NodeReading<'views> {
    pub(super) views: &'views mut VirtualViews,
    pub(super) shown: ShownSurface,
    pub(super) accessibility_focused: bool,
}

impl NodeReading<'_> {
    pub(super) fn read(&mut self, node: &NodeRef<'_>) -> Result<AccessibleNode, AospError> {
        let view = self.views.view_of(node)?;
        let parent = match exposed_parent(node) {
            Some(parent) => Some(self.views.view_of(&parent)?),
            None => None,
        };
        let children: Vec<_> = (node.filtered_children(common_filter))
            .map(|child| self.views.view_of(&child))
            .collect::<Result<_, _>>()?;
        let class = class_of(node, &children);
        let label_from_value = node.label_comes_from_value();
        Ok(AccessibleNode {
            view,
            parent,
            children,
            bounds: (node.bounding_box()).map(|bounds| self.shown.window_rect(rect_of(bounds))),
            class,
            text: (node.is_text_input() || label_from_value)
                .then(|| node.value())
                .flatten(),
            content_description: (!label_from_value).then(|| node.label()).flatten(),
            hint: node.placeholder().map(str::to_owned),
            states: states_of(node, self.accessibility_focused),
            actions: offered_actions(node, self.accessibility_focused),
            utf16_selection: utf16_selection(node),
            range: range_of(node),
            live_region: live_region_of(node),
        })
    }
}

pub(super) fn exposed_parent<'tree>(node: &NodeRef<'tree>) -> Option<NodeRef<'tree>> {
    node.filtered_parent(&common_filter_with_root_exception)
}

pub(super) fn exposed<'tree>(node: &NodeRef<'tree>) -> NodeRef<'tree> {
    match common_filter_with_root_exception(node) {
        FilterResult::Include => *node,
        FilterResult::ExcludeNode | FilterResult::ExcludeSubtree => {
            exposed_parent(node).unwrap_or(*node)
        }
    }
}

pub(super) fn input_focus(tree: &TreeState) -> Option<NodeRef<'_>> {
    tree.focus().filter(|focused| !focused.is_root())
}

pub(super) fn utf16_selection(node: &NodeRef<'_>) -> Option<Range<u32>> {
    if !node.supports_text_ranges() {
        return None;
    }
    let index = |position: accesskit_consumer::TextPosition<'_>| {
        u32::try_from(position.to_global_utf16_index()).ok()
    };
    Some(index(node.text_selection_anchor()?)?..index(node.text_selection_focus()?)?)
}

fn rect_of(bounds: accesskit::Rect) -> Rect {
    Rect::new(
        Dp::new(bounds.x0),
        Dp::new(bounds.y0),
        Dp::new(bounds.width()),
        Dp::new(bounds.height()),
    )
}

fn class_of(node: &NodeRef<'_>, children: &[AccessibleView]) -> NodeClass {
    if node.is_text_input() {
        return NodeClass::EditText;
    }
    match node.role() {
        Role::Button | Role::DefaultButton | Role::MenuItem | Role::Tab => NodeClass::Button,
        Role::CheckBox | Role::MenuItemCheckBox => NodeClass::CheckBox,
        Role::RadioButton | Role::MenuItemRadio => NodeClass::RadioButton,
        Role::Switch => NodeClass::Switch,
        Role::Slider => NodeClass::SeekBar,
        Role::ProgressIndicator | Role::Meter => NodeClass::ProgressBar,
        Role::Image => NodeClass::ImageView,
        Role::List | Role::ListBox | Role::Menu | Role::Tree => NodeClass::ListView,
        Role::Grid | Role::Table | Role::TreeGrid | Role::ListGrid => NodeClass::GridView,
        Role::ScrollView => match scroll_axis(node) {
            ScrollAxis::Vertical => NodeClass::ScrollView,
            ScrollAxis::Horizontal => NodeClass::HorizontalScrollView,
        },
        Role::ComboBox => NodeClass::Spinner,
        Role::TabList => NodeClass::TabWidget,
        Role::Label | Role::Heading | Role::Paragraph | Role::Link => NodeClass::TextView,
        _ if !children.is_empty() => NodeClass::ViewGroup,
        _ => NodeClass::View,
    }
}

fn states_of(node: &NodeRef<'_>, accessibility_focused: bool) -> BTreeSet<AccessibleState> {
    [
        (
            AccessibleState::Focusable,
            node.supports_action(Action::Focus, &common_filter),
        ),
        (
            AccessibleState::Focused,
            node.is_focused() && !node.is_root(),
        ),
        (AccessibleState::AccessibilityFocused, accessibility_focused),
        (AccessibleState::Checkable, node.toggled().is_some()),
        (
            AccessibleState::Checked,
            node.toggled() == Some(Toggled::True),
        ),
        (AccessibleState::Selected, node.is_selected() == Some(true)),
        (AccessibleState::Disabled, node.is_disabled()),
        (
            AccessibleState::Editable,
            node.is_text_input() && !node.is_read_only(),
        ),
        (
            AccessibleState::Password,
            node.role() == Role::PasswordInput,
        ),
        (AccessibleState::Heading, node.role() == Role::Heading),
        (AccessibleState::Multiline, node.is_multiline()),
    ]
    .into_iter()
    .filter_map(|(state, holds)| holds.then_some(state))
    .collect()
}

fn range_of(node: &NodeRef<'_>) -> Option<RangeValue> {
    Some(RangeValue {
        min: node.min_numeric_value()?,
        max: node.max_numeric_value()?,
        current: node.numeric_value()?,
    })
}

fn live_region_of(node: &NodeRef<'_>) -> LiveRegion {
    match node.live() {
        Live::Off => LiveRegion::Off,
        Live::Polite => LiveRegion::Polite,
        Live::Assertive => LiveRegion::Assertive,
    }
}
