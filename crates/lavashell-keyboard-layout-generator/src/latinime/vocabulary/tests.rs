// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn the_shift_code_leads_from_symbols_to_more_symbols_and_back() {
    assert_eq!(Code::Shift.key_on(Page::Letters), Key::Shift);
    assert_eq!(
        Code::Shift.key_on(Page::Symbols),
        Key::Page(Page::MoreSymbols)
    );
    assert_eq!(
        Code::Shift.key_on(Page::MoreSymbols),
        Key::Page(Page::Symbols)
    );
}

#[test]
fn the_symbol_switch_code_leads_from_letters_to_symbols_and_from_every_symbol_page_to_letters() {
    assert_eq!(
        Code::SwitchAlphaSymbol.key_on(Page::Letters),
        Key::Page(Page::Symbols)
    );
    for page in [Page::Symbols, Page::MoreSymbols] {
        assert_eq!(
            Code::SwitchAlphaSymbol.key_on(page),
            Key::Page(Page::Letters)
        );
    }
}
