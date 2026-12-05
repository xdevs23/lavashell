// SPDX-License-Identifier: GPL-3.0-only
use super::height_index::HeightIndex;
use lavashell_core::prelude::*;
use lavashell_core::view::CompositionError;
use std::{collections::HashMap, hash::Hash};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::lazy_list) struct RowShape {
    pub width: Dp,
    pub gap: Dp,
}

pub(super) struct RowKeys<K> {
    keys: Vec<K>,
    slots: HashMap<K, usize>,
}

impl<K: Clone + Eq + Hash> RowKeys<K> {
    pub(super) fn new(keys: Vec<K>) -> Result<Self, CompositionError> {
        let slots: HashMap<_, _> = keys.iter().cloned().zip(0..).collect();
        if slots.len() == keys.len() {
            Ok(Self { keys, slots })
        } else {
            Err(CompositionError::DuplicateItemKey)
        }
    }
}

pub(super) struct MeasuredRows<K> {
    keys: Vec<K>,
    slots: HashMap<K, usize>,
    index: HeightIndex,
    shape: RowShape,
    pixel: Dp,
}

impl<K> MeasuredRows<K> {
    pub(super) fn new() -> Self {
        Self {
            keys: Vec::new(),
            slots: HashMap::new(),
            index: HeightIndex::new(Vec::new()),
            shape: RowShape::default(),
            pixel: Dp::ZERO,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.keys.len()
    }

    pub(super) fn pixel(&self) -> Dp {
        self.pixel
    }

    pub(super) fn set_pixel(&mut self, pixel: Dp) {
        self.pixel = pixel;
    }

    pub(super) fn same_length(&self, a: Dp, b: Dp) -> bool {
        (a - b).abs() < self.pixel
    }

    pub(super) fn shape(&self) -> RowShape {
        self.shape
    }

    pub(super) fn has_shape(&self, shape: RowShape) -> bool {
        self.same_length(self.shape.width, shape.width) && self.shape.gap == shape.gap
    }

    pub(super) fn change_shape(&mut self, shape: RowShape) {
        self.shape = shape;
        self.index.forget_measurements();
    }

    pub(super) fn height(&self, slot: usize) -> Dp {
        (self.index.height(slot) - self.shape.gap).max(Dp::ZERO)
    }

    pub(super) fn measure(&mut self, slot: usize, height: Dp) {
        self.index.measure(slot, height + self.shape.gap);
    }

    pub(super) fn prefix(&self, end: usize) -> Dp {
        self.index.prefix(end)
    }

    pub(super) fn end_of(&self, slot: usize) -> Dp {
        self.prefix(slot) + self.height(slot)
    }

    pub(super) fn total(&self) -> Dp {
        (self.index.total() - self.shape.gap).max(Dp::ZERO)
    }

    pub(super) fn find(&self, offset: Dp) -> usize {
        self.index.find(offset)
    }
}

impl<K: Clone + Eq + Hash> MeasuredRows<K> {
    pub(super) fn has_keys(&self, keys: &[K]) -> bool {
        self.keys == keys
    }

    pub(super) fn replace_keys(&mut self, keys: RowKeys<K>) {
        let RowKeys { keys, slots } = keys;
        let previous: HashMap<_, _> = (self.keys.iter().cloned())
            .zip(self.index.heights().iter().copied())
            .collect();
        let heights = (keys.iter())
            .map(|key| previous.get(key).copied().flatten())
            .collect();
        self.index.replace(heights);
        self.keys = keys;
        self.slots = slots;
    }

    pub(super) fn accepted(&self, key: &K, shape: RowShape, measured: Dp) -> Option<(usize, Dp)> {
        if !self.has_shape(shape) {
            return None;
        }
        let slot = *self.slots.get(key)?;
        let height = measured.max(self.pixel);
        let taken = self.index.heights()[slot];
        let same = taken.is_some_and(|taken| self.same_length(taken, height + shape.gap));
        (!same).then_some((slot, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TestError;

    fn wide(width: Dp) -> RowShape {
        RowShape {
            width,
            gap: Dp::ZERO,
        }
    }

    fn with_keys(keys: &[char], shape: RowShape) -> Result<MeasuredRows<char>, CompositionError> {
        let mut rows = MeasuredRows::new();
        rows.set_pixel(1.dp());
        rows.change_shape(shape);
        rows.replace_keys(RowKeys::new(keys.to_vec())?);
        Ok(rows)
    }

    #[test]
    fn reordering_the_keys_keeps_the_heights_of_the_keys_that_stay() -> Result<(), TestError> {
        let mut rows = with_keys(&['a', 'b', 'c'], wide(300.dp()))?;
        rows.measure(1, 150.dp());
        rows.replace_keys(RowKeys::new(vec!['c', 'b', 'a', 'd'])?);
        assert_eq!(rows.accepted(&'b', wide(300.dp()), 150.dp()), None);
        assert_eq!(
            rows.accepted(&'b', wide(300.dp()), 90.dp()),
            Some((1, 90.dp()))
        );
        assert_eq!(
            rows.accepted(&'a', wide(300.dp()), 90.dp()),
            Some((2, 90.dp()))
        );
        Ok(())
    }

    #[test]
    fn a_measurement_is_taken_only_for_a_key_that_stays_at_the_current_width()
    -> Result<(), TestError> {
        let rows = with_keys(&['a', 'b'], wide(300.dp()))?;
        assert_eq!(
            rows.accepted(&'a', wide(400.dp()), 90.dp()),
            None,
            "an old width"
        );
        assert_eq!(
            rows.accepted(&'z', wide(300.dp()), 90.dp()),
            None,
            "a removed key"
        );
        assert_eq!(
            rows.accepted(&'a', wide(300.dp()), 0.dp()),
            Some((0, 1.dp())),
            "no row is lower than a pixel"
        );
        Ok(())
    }

    #[test]
    fn two_equal_keys_are_refused() {
        assert!(matches!(
            RowKeys::new(vec!['a', 'a']),
            Err(CompositionError::DuplicateItemKey)
        ));
    }

    #[test]
    fn a_gap_separates_the_rows_and_never_follows_the_last_one() -> Result<(), TestError> {
        let gap = RowShape {
            width: 300.dp(),
            gap: 10.dp(),
        };
        let mut rows = with_keys(&['a', 'b', 'c'], gap)?;
        for (slot, height) in [(0, 40.dp()), (1, 60.dp()), (2, 20.dp())] {
            rows.measure(slot, height);
        }
        assert_eq!(rows.prefix(1), 50.dp());
        assert_eq!(rows.prefix(2), 120.dp());
        assert_eq!(rows.height(1), 60.dp());
        assert_eq!(rows.end_of(1), 110.dp());
        assert_eq!(rows.total(), 140.dp());
        assert_eq!(rows.find(115.dp()), 1, "the gap after a row belongs to it");
        assert_eq!(rows.accepted(&'b', gap, 60.dp()), None);
        assert_eq!(rows.accepted(&'b', gap, 70.dp()), Some((1, 70.dp())));
        Ok(())
    }
}
