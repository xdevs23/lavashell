// SPDX-License-Identifier: GPL-3.0-only
use super::Layout;

#[derive(Debug)]
pub struct ShippedLayouts;

include!(concat!(env!("OUT_DIR"), "/layouts.rs"));

impl ShippedLayouts {
    #[must_use]
    pub fn find(id: &str) -> Option<&'static Layout> {
        Self::ALL.iter().copied().find(|layout| layout.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layouts::Shift;

    #[test]
    fn two_layouts_do_not_share_an_id() {
        let layouts = ShippedLayouts::ALL;
        for (position, layout) in layouts.iter().enumerate() {
            assert!(
                layouts[position + 1..].iter().all(|other| layout != other),
                "{} is shipped once",
                layout.id
            );
        }
    }

    #[test]
    fn the_ids_saved_before_the_layouts_came_from_latinime_still_find_the_layouts_for_those_ids() {
        for id in ["en-qwerty", "de-qwertz", "fr-azerty", "pt-qwerty"] {
            assert_eq!(ShippedLayouts::find(id).map(|layout| layout.id), Some(id));
        }
        assert_eq!(ShippedLayouts::find("xx-unknown"), None);
    }

    #[test]
    fn every_layout_types_each_letter_with_one_key_and_lists_other_texts_on_it() {
        for layout in ShippedLayouts::ALL {
            let mut texts: Vec<&str> = (layout.typed_letters(Shift::Off))
                .map(|typed| typed.output.text)
                .collect();
            let count = texts.len();
            texts.sort_unstable();
            texts.dedup();
            assert_eq!(texts.len(), count, "{} has each letter once", layout.id);
            for typed in layout.typed_letters(Shift::Off) {
                assert!(
                    (typed.more.iter()).all(|more| more.text != typed.output.text),
                    "{} types {} with its key itself",
                    layout.id,
                    typed.output.text
                );
            }
        }
    }
}
