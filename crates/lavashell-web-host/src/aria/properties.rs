// SPDX-License-Identifier: GPL-3.0-only
use super::role::aria_role;
use super::{AriaMutation, node_id};
use accesskit::{Invalid, Live, NodeId, Toggled};
use accesskit_consumer::NodeRef;
use lavashell_core::FlagSet;
use lavashell_core::geometry::Rect;
use lavashell_core::units::Dp;
use lavashell_enum_values::flag_set;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ValueRange {
    pub now: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

flag_set!(
    enum AriaState in AriaStates {
        Disabled,
        ReadOnly,
        Required,
        Busy,
        Modal,
    }
    const ALL;
);

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AriaProperties {
    role: Option<&'static str>,
    label: Option<String>,
    text: Option<String>,
    role_description: Option<String>,
    description: Option<String>,
    described_by: Vec<NodeId>,
    controls: Vec<NodeId>,
    position_in_set: Option<usize>,
    size_of_set: Option<usize>,
    level: Option<usize>,
    value_text: Option<String>,
    value_range: Option<ValueRange>,
    checked: Option<&'static str>,
    expanded: Option<bool>,
    selected: Option<bool>,
    states: AriaStates,
    invalid: Option<&'static str>,
    live: Option<&'static str>,
    bounds: Option<Rect>,
}

macro_rules! changed_properties {
    ($node:expr, $earlier:expr, $later:expr, [$($field:ident => $variant:ident),* $(,)?]) => {{
        let (node, earlier, later) = ($node, $earlier, $later);
        let mut mutations = Vec::new();
        $(
            if earlier.$field != later.$field {
                mutations.push(AriaMutation::$variant {
                    node,
                    $field: later.$field.clone(),
                });
            }
        )*
        mutations
    }};
}

pub(super) struct ReadNode {
    pub(super) properties: AriaProperties,
    pub(super) sources: Vec<NodeId>,
}

impl AriaProperties {
    pub(super) fn read(node: &NodeRef<'_>) -> ReadNode {
        let data = node.data();
        let role = aria_role(node.role());
        let labelled_by = data.labelled_by();
        let (name, value_text) = if node.label_comes_from_value() {
            (node.label().or_else(|| node.value()), None)
        } else if labelled_by.is_empty() {
            (
                data.label().map(str::to_owned),
                data.value().map(str::to_owned),
            )
        } else {
            (node.label(), data.value().map(str::to_owned))
        };
        let mut sources = labelled_by.to_vec();
        let position_in_set = (data.position_in_set()).and_then(|position| position.checked_add(1));
        let size_of_set = position_in_set.and_then(|_| set_size_from_container(node, &mut sources));
        let holds_elements = node.children().next().is_some();
        let (label, text) = match role {
            None if !holds_elements => (None, name),
            Some(_) | None => (name, None),
        };
        let value_range = ValueRange {
            now: data.numeric_value(),
            min: data.min_numeric_value(),
            max: data.max_numeric_value(),
        };
        let properties = Self {
            role,
            label,
            text,
            role_description: data.role_description().map(str::to_owned),
            description: node.description(),
            described_by: data.described_by().to_vec(),
            controls: data.controls().to_vec(),
            position_in_set,
            size_of_set,
            level: data.level().and_then(|level| level.checked_add(1)),
            value_text,
            value_range: (value_range != ValueRange::default()).then_some(value_range),
            checked: data.toggled().map(aria_checked),
            expanded: data.is_expanded(),
            selected: data.is_selected(),
            states: AriaStates::new(
                [
                    (data.is_disabled(), AriaState::Disabled),
                    (data.is_read_only(), AriaState::ReadOnly),
                    (data.is_required(), AriaState::Required),
                    (data.is_busy(), AriaState::Busy),
                    (data.is_modal(), AriaState::Modal),
                ]
                .into_iter()
                .filter_map(|(held, state)| held.then_some(state)),
            ),
            invalid: data.invalid().map(aria_invalid),
            live: data.live().and_then(aria_live),
            bounds: node.bounding_box().map(|bounds| {
                Rect::new(
                    Dp::new(bounds.x0),
                    Dp::new(bounds.y0),
                    Dp::new(bounds.width()),
                    Dp::new(bounds.height()),
                )
            }),
        };
        ReadNode {
            properties,
            sources,
        }
    }

    pub(super) fn changes_from(&self, earlier: &Self, node: NodeId) -> Vec<AriaMutation> {
        let states = (AriaState::ALL.into_iter())
            .filter(|state| earlier.states.contains(*state) != self.states.contains(*state))
            .map(|state| state.mutation(node, self.states.contains(state)));
        let mut mutations = changed_properties!(node, earlier, self, [
            role => SetRole,
            label => SetLabel,
            text => SetText,
            role_description => SetRoleDescription,
            description => SetDescription,
            described_by => SetDescribedBy,
            controls => SetControls,
            position_in_set => SetPositionInSet,
            size_of_set => SetSizeOfSet,
            level => SetLevel,
            value_text => SetValueText,
            value_range => SetValueRange,
            checked => SetChecked,
            expanded => SetExpanded,
            selected => SetSelected,
            invalid => SetInvalid,
            live => SetLiveRegion,
            bounds => SetBoundsCss,
        ]);
        mutations.extend(states);
        mutations
    }
}

fn set_size_from_container(item: &NodeRef<'_>, sources: &mut Vec<NodeId>) -> Option<usize> {
    let mut parent = item.parent();
    while let Some(container) = parent {
        sources.push(node_id(&container));
        if let Some(size) = container.size_of_set() {
            return Some(size);
        }
        parent = container.parent();
    }
    None
}

impl AriaState {
    fn mutation(self, node: NodeId, held: bool) -> AriaMutation {
        match self {
            Self::Disabled => AriaMutation::SetDisabled {
                node,
                disabled: held,
            },
            Self::ReadOnly => AriaMutation::SetReadOnly {
                node,
                read_only: held,
            },
            Self::Required => AriaMutation::SetRequired {
                node,
                required: held,
            },
            Self::Busy => AriaMutation::SetBusy { node, busy: held },
            Self::Modal => AriaMutation::SetModal { node, modal: held },
        }
    }
}

// https://www.w3.org/TR/2023/REC-wai-aria-1.2-20230606/#aria-checked
fn aria_checked(toggled: Toggled) -> &'static str {
    match toggled {
        Toggled::False => "false",
        Toggled::True => "true",
        Toggled::Mixed => "mixed",
    }
}

// https://www.w3.org/TR/2023/REC-wai-aria-1.2-20230606/#aria-invalid
fn aria_invalid(invalid: Invalid) -> &'static str {
    match invalid {
        Invalid::True => "true",
        Invalid::Grammar => "grammar",
        Invalid::Spelling => "spelling",
    }
}

// https://www.w3.org/TR/2023/REC-wai-aria-1.2-20230606/#aria-live
fn aria_live(live: Live) -> Option<&'static str> {
    match live {
        Live::Off => None,
        Live::Polite => Some("polite"),
        Live::Assertive => Some("assertive"),
    }
}
