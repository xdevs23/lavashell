// SPDX-License-Identifier: GPL-3.0-only
use accesskit::NodeId;

const ID_PREFIX: &str = "lavashell-aria-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AriaIdScope(u64);

impl AriaIdScope {
    #[must_use]
    pub const fn new(instance: u64) -> Self {
        Self(instance)
    }

    #[must_use]
    pub fn container_id(self) -> String {
        format!("{ID_PREFIX}{}", self.0)
    }

    #[must_use]
    pub fn element_id(self, node: NodeId) -> String {
        format!("{ID_PREFIX}{}-{}", self.0, node.0)
    }

    #[must_use]
    pub fn parse_element_id(self, dom_id: &str) -> Option<NodeId> {
        let rest = dom_id.strip_prefix(ID_PREFIX)?;
        let (instance, node) = rest.split_once('-')?;
        if !is_canonical_u64(instance) || !is_canonical_u64(node) {
            return None;
        }
        if instance.parse::<u64>().ok()? != self.0 {
            return None;
        }
        node.parse::<u64>().ok().map(NodeId)
    }

    #[must_use]
    pub fn id_list(self, nodes: &[NodeId]) -> Option<String> {
        if nodes.is_empty() {
            return None;
        }
        let mut ids = String::new();
        for (index, node) in nodes.iter().enumerate() {
            if index > 0 {
                ids.push(' ');
            }
            ids.push_str(&self.element_id(*node));
        }
        Some(ids)
    }
}

fn is_canonical_u64(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AriaChildPlacement {
    AlreadyInPlace,
    InsertBeforeIndex(usize),
}

#[must_use]
pub const fn plan_child_placement(
    current_index: Option<usize>,
    target_index: usize,
) -> AriaChildPlacement {
    match current_index {
        Some(current) if current == target_index => AriaChildPlacement::AlreadyInPlace,
        Some(current) if current < target_index => {
            AriaChildPlacement::InsertBeforeIndex(target_index.saturating_add(1))
        }
        Some(_) | None => AriaChildPlacement::InsertBeforeIndex(target_index),
    }
}

// https://www.w3.org/TR/2023/REC-wai-aria-1.2-20230606/#valuetype_true-false
#[must_use]
pub const fn aria_bool(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

// https://www.w3.org/TR/2023/REC-wai-aria-1.2-20230606/#valuetype_number
#[must_use]
pub fn aria_number(value: f64) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    if value == 0.0 {
        return Some(String::from("0"));
    }
    Some(value.to_string())
}
