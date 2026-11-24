// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const QWERTY: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

fn offered(host: &mut Host, name: &str) -> Result<Vec<String>, TestError> {
    let at = key(&host.view, name)?;
    host.view.input(InputEvent::TouchDown(finger(1, at)));
    host.at(host.time + LONG_PRESS)?;
    let mut items: Vec<_> = (host.view.accessibility().nodes.values())
        .filter(|node| node.role == Role::MenuItem)
        .collect();
    items.sort_by(|first, second| first.bounds.x.total_cmp(&second.bounds.x));
    let names = items.iter().filter_map(|item| item.name.clone()).collect();
    host.view.input(InputEvent::TouchCancel(touch(1)));
    host.frame()?;
    Ok(names)
}

#[test]
fn the_symbol_page_is_the_page_of_the_shown_layout() -> Result<(), TestError> {
    let first = static_layout("xx-first", QWERTY, &[], &[]);
    let second = static_layout("xx-second", QWERTY, &[], &[]);
    let (config, facts) = offering(vec![first, second]);
    let mut host = Host::on(config, facts)?;
    host.start(TextHints::default(), "")?;
    for name in [
        "Symbols",
        "xx-first",
        "Letters",
        "Switch layout",
        "Symbols",
        "xx-second",
    ] {
        tap(&mut host.view, name)?;
        host.frame()?;
    }
    assert_eq!(
        host.sent(),
        [Host::commit("xx-first"), Host::commit("xx-second")]
    );
    Ok(())
}

#[test]
fn a_long_press_offers_the_letters_of_the_shown_layout_and_then_of_every_configured_layout()
-> Result<(), TestError> {
    let first = static_layout("xx-first", QWERTY, &[("a", "àá"), ("o", "ö")], &[]);
    let second = static_layout("xx-second", QWERTY, &[("a", "âá"), ("c", "ç")], &[]);
    let (config, facts) = offering(vec![first, second]);
    let mut host = Host::on(config, facts)?;
    host.start(TextHints::default(), "")?;
    assert_eq!(offered(&mut host, "a")?, ["à", "á", "â"]);
    assert_eq!(offered(&mut host, "c")?, ["ç"]);
    assert_eq!(offered(&mut host, "o")?, ["ö"]);
    host.settings
        .update(|settings| settings.layouts = vec![second, first]);
    host.frame()?;
    assert_eq!(offered(&mut host, "a")?, ["â", "á", "à"]);
    host.settings
        .update(|settings| settings.layouts = vec![first]);
    host.frame()?;
    let no_letters: [&str; 0] = [];
    assert_eq!(offered(&mut host, "c")?, no_letters);
    assert!(host.sent().is_empty(), "a cancelled press types nothing");
    Ok(())
}

#[test]
fn a_long_press_leaves_out_the_letters_that_have_a_key_on_the_shown_layout() -> Result<(), TestError>
{
    let keyed = static_layout(
        "xx-keyed",
        ["qwertyuiop", "asdfghjklà", "zxcvbnm"],
        &[("a", "à")],
        &[],
    );
    let plain = static_layout("xx-plain", QWERTY, &[("a", "áà")], &[]);
    let (config, facts) = offering(vec![keyed, plain]);
    let mut host = Host::on(config, facts)?;
    host.start(TextHints::default(), "")?;
    assert!(has(&host.view, &Role::Button, "à"));
    assert_eq!(offered(&mut host, "a")?, ["á"]);
    tap(&mut host.view, "Switch layout")?;
    host.frame()?;
    assert!(!has(&host.view, &Role::Button, "à"));
    assert_eq!(offered(&mut host, "a")?, ["á", "à"]);
    Ok(())
}

#[test]
fn a_long_press_offers_the_letters_of_the_shown_layout_while_no_layout_is_configured()
-> Result<(), TestError> {
    let shown = static_layout("xx-shown", QWERTY, &[("a", "àá")], &[]);
    let (config, facts) = offering(vec![]);
    let mut host = Host::on(config, facts)?;
    host.layout.set(shown);
    host.start(TextHints::default(), "")?;
    assert_eq!(offered(&mut host, "a")?, ["à", "á"]);
    Ok(())
}

#[test]
fn a_long_press_released_in_place_types_the_first_more_key() -> Result<(), TestError> {
    let sharp = static_layout("xx-sharp", QWERTY, &[("s", "ßś")], &[]);
    let (config, facts) = offering(vec![sharp]);
    let mut host = Host::on(config, facts)?;
    host.start(TextHints::default(), "")?;
    let at = key(&host.view, "s")?;
    host.view.input(InputEvent::TouchDown(finger(1, at)));
    host.at(host.time + LONG_PRESS)?;
    host.view.input(InputEvent::TouchUp(finger(1, at)));
    assert_eq!(host.sent(), [Host::commit("ß")]);
    Ok(())
}

#[test]
fn each_key_with_a_hint_shows_it_inside_the_key_and_keeps_its_letter_as_name()
-> Result<(), TestError> {
    let hints = &[("q", "1"), ("w", "2"), ("e", "3")];
    let hinted = static_layout("xx-hinted", QWERTY, &[], hints);
    let (config, facts) = offering(vec![hinted]);
    let mut host = Host::on(config, facts)?;
    host.start(TextHints::default(), "")?;
    for (letter, hint) in hints {
        let key = node(&host.view, &Role::Button, letter)?.bounds;
        let painted_hint = painted(&host.scene, &|command| match command {
            DrawCommand::Text { text, rect, .. } if text == hint => Some(*rect),
            _ => None,
        });
        assert!(
            painted_hint.iter().any(|rect| key.contains(rect.center())),
            "the key {letter} shows the hint {hint}"
        );
    }
    Ok(())
}
