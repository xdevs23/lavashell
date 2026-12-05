// SPDX-License-Identifier: GPL-3.0-only
use super::LazyList;
use lavashell_core::prelude::*;

#[derive(Clone, Copy)]
pub(super) enum ContentKind {
    Rows,
    Sections,
}

impl ContentKind {
    pub fn container<K: 'static>(
        self,
        list: &LazyList<K>,
        count: usize,
        columns: usize,
    ) -> Modifier {
        match self {
            Self::Rows => {
                let list = list.clone();
                collection(count, columns, move |index| list.reveal(index))
            }
            Self::Sections => Modifier::new().semantics(Semantics {
                role: Some(Role::ScrollView),
                ..Semantics::default()
            }),
        }
    }

    pub fn composes_all_for_content_size(self, viewport: Viewport) -> bool {
        matches!(self, Self::Sections) && viewport.size == Size::ZERO
    }

    pub fn follows_end_from_start(self) -> bool {
        matches!(self, Self::Rows)
    }

    pub fn item(self, row: usize, column: usize) -> Modifier {
        match self {
            Self::Rows => collection_item(row, column),
            Self::Sections => Modifier::new(),
        }
    }
}

fn collection(count: usize, columns: usize, reveal: impl Fn(usize) + 'static) -> Modifier {
    Modifier::new()
        .semantics(Semantics {
            role: Some(Role::List),
            collection: Some(CollectionInfo {
                rows: Some(count.div_ceil(columns)),
                columns: Some(columns),
                item_count: Some(count),
                ..CollectionInfo::default()
            }),
            ..Semantics::default()
        })
        .on_accessibility_action(ActionKind::RevealCollectionItem, move |action| {
            if let AccessibilityAction::RevealCollectionItem { row, column } = action
                && let Some(index) = row.checked_mul(columns).and_then(|n| n.checked_add(column))
                && column < columns
                && index < count
            {
                reveal(index);
            }
            Ok(())
        })
}

fn collection_item(row: usize, column: usize) -> Modifier {
    Modifier::new().semantics(Semantics {
        role: Some(Role::ListItem),
        mode: SemanticsMode::MergeDescendants,
        item: Some(CollectionItem {
            row,
            column,
            row_span: 1,
            column_span: 1,
            ..CollectionItem::default()
        }),
        ..Semantics::default()
    })
}
