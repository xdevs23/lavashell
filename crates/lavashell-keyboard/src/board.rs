// SPDX-License-Identifier: GPL-3.0-only
use crate::layouts::{Key, Layout, Page, Percent, Shift, Slot};
use lavashell_core::prelude::{Dp, Insets, Key as KeyCode, LayoutDirection, Point, Rect};
use std::iter::repeat_n;

pub(crate) const GAP: Dp = Dp::new(8.0);

pub(crate) const ROW_DIRECTION: LayoutDirection = LayoutDirection::LeftToRight;

pub(crate) const FUSE_DISTANCE: Dp = Dp::new(GAP.get() / 2.0);

pub(crate) const PADDING: Insets = Insets {
    top: Dp::new(12.0),
    right: Dp::new(12.0),
    bottom: Dp::new(10.0),
    left: Dp::new(12.0),
};

pub(crate) const FUSED_ROWS: f64 = 4.0;

pub(crate) fn row_numbers(count: f64) -> impl Iterator<Item = f64> {
    (0_u32..).map(f64::from).take_while(move |row| *row < count)
}

pub(crate) const CHARACTER: Percent = Percent::from_percent(10);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct KeyAt {
    pub row: usize,
    pub slot: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Board {
    pub rows: Vec<Vec<Slot>>,
}

impl Board {
    pub fn new(layout: &Layout, page: Page, shift: Shift, layouts: &[&Layout]) -> Self {
        let globe = layouts.len() > 1;
        Self {
            rows: (layout.rows(page, shift).iter())
                .map(|row| {
                    if globe {
                        row.to_vec()
                    } else {
                        without_globe(row)
                    }
                })
                .collect(),
        }
    }

    pub fn row_count(&self) -> f64 {
        self.rows.iter().map(|_| 1.0).sum()
    }

    pub fn key(&self, at: KeyAt) -> Option<Key> {
        self.rows.get(at.row)?.get(at.slot)?.key
    }

    pub fn keys(&self) -> impl Iterator<Item = (KeyAt, Key)> + '_ {
        (self.rows.iter().enumerate()).flat_map(|(row, slots)| {
            (slots.iter().enumerate())
                .filter_map(move |(slot, entry)| Some((KeyAt { row, slot }, entry.key?)))
        })
    }

    fn start(&self, at: KeyAt) -> Percent {
        spans(&self.rows[at.row][..at.slot])
    }

    fn middle(&self, at: KeyAt) -> Percent {
        self.start(at) + self.start(at) + self.rows[at.row][at.slot].span
    }

    fn nearest_in(&self, row: usize, middle: Percent) -> Option<KeyAt> {
        (self.keys())
            .filter(|(at, _)| at.row == row)
            .min_by_key(|(at, _)| (self.middle(*at) - middle).abs())
            .map(|(at, _)| at)
    }

    pub fn nearest(&self, at: KeyAt) -> Option<KeyAt> {
        let row = at.row.min(self.rows.len().checked_sub(1)?);
        let slot = at.slot.min(self.rows[row].len().checked_sub(1)?);
        self.nearest_in(row, self.middle(KeyAt { row, slot }))
    }

    pub fn step(&self, from: KeyAt, arrow: KeyCode) -> Option<KeyAt> {
        let keys: Vec<_> = self.keys().map(|(at, _)| at).collect();
        let index = keys.iter().position(|at| *at == from)?;
        match arrow {
            KeyCode::Left => index.checked_sub(1).map(|index| keys[index]),
            KeyCode::Right => keys.get(index + 1).copied(),
            KeyCode::Up => self.nearest_in(from.row.checked_sub(1)?, self.middle(from)),
            KeyCode::Down => self.nearest_in(from.row + 1, self.middle(from)),
            _ => None,
        }
    }
}

fn spans(slots: &[Slot]) -> Percent {
    slots.iter().map(|slot| slot.span).sum()
}

fn without_globe(row: &[Slot]) -> Vec<Slot> {
    let globe = |slot: &&Slot| slot.key == Some(Key::Globe);
    let freed: Percent = row.iter().filter(globe).map(|slot| slot.span).sum();
    (row.iter())
        .filter(|slot| !globe(slot))
        .map(|slot| match slot.key {
            Some(Key::Space) => Slot {
                span: slot.span + freed,
                ..*slot
            },
            _ => *slot,
        })
        .collect()
}

pub(crate) fn at_both_ends(length: Dp) -> Dp {
    length * 2.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    row: Dp,
    key_height: Dp,
    panel: Rect,
    screen: Rect,
}

impl Grid {
    pub fn new(panel: Rect, screen: Rect, key_height: Dp) -> Self {
        let inner = panel.width - PADDING.left - PADDING.right;
        Self {
            row: (inner + GAP).max(Dp::ZERO),
            key_height,
            panel,
            screen,
        }
    }

    pub fn fit_left(&self, x: Dp, width: Dp) -> Dp {
        let screen = self.screen;
        x.min(screen.x + screen.width - width).max(screen.x)
    }

    pub fn fit_top(&self, y: Dp) -> Dp {
        y.max(self.screen.y)
    }

    pub fn panel_width(&self) -> Dp {
        self.panel.width
    }

    pub fn key_height_in(panel_height: Dp, rows: f64) -> Dp {
        let keys = panel_height - GAP * (rows - 1.0) - PADDING.top - PADDING.bottom;
        keys.max(Dp::ZERO) / rows
    }

    pub fn key_height(&self) -> Dp {
        self.key_height
    }

    fn length(&self, share: Percent) -> Dp {
        self.row * share.share_of_whole()
    }

    pub fn width(&self, span: Percent) -> Dp {
        (self.length(span) - GAP).max(Dp::ZERO)
    }

    pub fn rect(&self, board: &Board, at: KeyAt) -> Rect {
        let origin = Point::new(self.panel.x + PADDING.left, self.panel.y + PADDING.top);
        let above: Dp = repeat_n(self.key_height + GAP, at.row).sum();
        Rect::new(
            origin.x + self.length(board.start(at)),
            origin.y + above,
            self.width(board.rows[at.row][at.slot].span),
            self.key_height,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use icu_locale_core::subtags::language;
    use lavashell_core::numbers::count_f64;
    use lavashell_keyboard_layout::Letters;

    const fn slot(key: Key, percent: i32) -> Slot {
        Slot {
            key: Some(key),
            span: Percent::from_percent(percent),
        }
    }

    const BOTTOM_ROW: &[&[Slot]] = &[&[
        slot(Key::Hide, 10),
        slot(Key::Page(Page::Symbols), 15),
        slot(Key::Globe, 10),
        slot(Key::Space, 50),
        slot(Key::Action, 15),
    ]];

    const SPACE_ROW: Layout = Layout {
        id: "xx-space",
        language: language!("xx"),
        region: None,
        name: "xx",
        arrangement: "xx",
        letters: Letters {
            off: BOTTOM_ROW,
            automatic: BOTTOM_ROW,
            manual: BOTTOM_ROW,
            locked: BOTTOM_ROW,
        },
        symbols: BOTTOM_ROW,
        more_symbols: BOTTOM_ROW,
    };

    #[test]
    fn the_space_bar_replaces_the_globe_key_when_there_is_a_single_layout() {
        let row = |configured: &[&Layout]| {
            let board = Board::new(&SPACE_ROW, Page::Letters, Shift::Off, configured);
            board.rows.concat()
        };
        let span_of = |slots: &[Slot], wanted: Key| {
            (slots.iter())
                .find(|slot| slot.key == Some(wanted))
                .map(|slot| slot.span)
        };
        let (alone, switching) = (row(&[&SPACE_ROW]), row(&[&SPACE_ROW, &SPACE_ROW]));
        assert_eq!(span_of(&alone, Key::Globe), None);
        assert_eq!(span_of(&switching, Key::Globe), Some(CHARACTER));
        assert_eq!(
            span_of(&alone, Key::Space),
            span_of(&switching, Key::Space).map(|space| space + CHARACTER)
        );
        assert_eq!(spans(&alone), spans(&switching));
    }

    #[test]
    fn ten_letters_and_the_gaps_between_them_fill_a_docked_panel() {
        let panel = Rect::new(Dp::ZERO, Dp::ZERO, Dp::new(400.0), Dp::new(300.0));
        let grid = Grid::new(panel, panel, Dp::new(60.0));
        let row = grid.width(CHARACTER) * 10.0 + GAP * 9.0;
        let inner = panel.width - PADDING.left - PADDING.right;
        assert!((row - inner).abs() < Dp::new(0.001), "{row:?} of {inner:?}");
    }

    #[test]
    fn the_row_numbers_count_the_rows_asked_for() {
        assert_eq!(count_f64(row_numbers(FUSED_ROWS).count()), Ok(FUSED_ROWS));
    }

    #[test]
    fn the_height_of_a_key_is_what_the_panel_leaves_after_its_padding_and_gaps() {
        let key_height = Dp::new(76.0);
        let panel = key_height * 4.0 + GAP * 3.0 + PADDING.top + PADDING.bottom;
        assert_eq!(Grid::key_height_in(panel, 4.0), key_height);
        assert_eq!(Grid::key_height_in(Dp::ZERO, 4.0), Dp::ZERO);
    }
}
