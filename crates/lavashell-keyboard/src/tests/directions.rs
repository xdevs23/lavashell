// SPDX-License-Identifier: GPL-3.0-only
use super::dock::{MARK, icon_starts, word_bounds};
use super::painted::{painted, previews};
use super::popups::{bounds, host_at, long_press};
use super::*;
use crate::look::HEADING_INDENT;
use crate::popup::LIST_PADDING;

const MIRRORED_GLYPH: &str = "(";

fn mirrored_glyph_layout() -> &'static Layout {
    static_layout(
        "xx-mirrored",
        ["qwertyuiop", "asdfghjkl(", "zxcvbnm"],
        &[("g", "àá")],
        &[("q", "1")],
    )
}

fn named(id: &'static str, name: &'static str, arrangement: &'static str) -> &'static Layout {
    Box::leak(Box::new(Layout {
        name,
        arrangement,
        ..*static_layout(id, ["qwertyuiop", "asdfghjkl", "zxcvbnm"], &[], &[])
    }))
}

fn host_in(direction: LayoutDirection, layouts: Vec<&'static Layout>) -> Result<Host, TestError> {
    let mut host = host_at(Placement::FullWidth, layouts)?;
    host.platform(|facts| facts.layout_direction = direction);
    host.settle()?;
    Ok(host)
}

fn key_places(host: &Host) -> Vec<(String, Rect)> {
    let mut places: Vec<(String, Rect)> = (host.view.accessibility().nodes.values())
        .filter(|node| node.role == Role::Button)
        .filter_map(|node| Some((node.name.clone()?, node.bounds)))
        .collect();
    places.sort_by(|first, second| first.0.cmp(&second.0));
    places
}

fn painted_text(host: &Host, wanted: &str, direction: LayoutDirection) -> Vec<Rect> {
    painted(&host.scene, &|command| match command {
        DrawCommand::Text { text, rect, style }
            if text == wanted && style.paragraph_direction(text) == direction =>
        {
            Some(*rect)
        }
        _ => None,
    })
}

#[test]
fn keys_keep_their_physical_places_and_texts_under_a_right_to_left_platform()
-> Result<(), TestError> {
    let layout = mirrored_glyph_layout();
    let left_to_right = key_places(&host_in(LayoutDirection::LeftToRight, vec![layout])?);
    let mut host = host_in(LayoutDirection::RightToLeft, vec![layout])?;
    assert_eq!(key_places(&host), left_to_right);
    let x_of = |name: &str| Ok::<_, TestError>(bounds(&host, &Role::Button, name)?.x);
    assert!(x_of("q")? < x_of("p")?);
    assert!(x_of("Shift")? < x_of("Delete")?);
    assert!(x_of("Hide keyboard")? < x_of("Enter")?);
    tap(&mut host.view, "q")?;
    host.frame()?;
    tap(&mut host.view, MIRRORED_GLYPH)?;
    host.frame()?;
    assert_eq!(
        host.sent(),
        [Host::commit("q"), Host::commit(MIRRORED_GLYPH)]
    );
    Ok(())
}

#[test]
fn a_held_key_shows_its_preview_and_more_letters_over_itself_under_either_platform_direction()
-> Result<(), TestError> {
    let mut shown = Vec::new();
    for direction in LayoutDirection::ALL {
        let mut host = host_in(direction, vec![mirrored_glyph_layout()])?;
        let key = bounds(&host, &Role::Button, "g")?;
        host.view
            .input(InputEvent::TouchDown(finger(1, key.center())));
        host.frame()?;
        let preview = previews(&host.scene);
        assert_eq!(preview.len(), 1, "{direction:?}");
        let middle = preview[0].x + preview[0].width / 2.0;
        assert!(near_length(middle, key.center().x), "{direction:?}");
        host.at(host.time + LONG_PRESS)?;
        let strip = bounds(&host, &Role::Menu, "More letters")?;
        let letters = [
            bounds(&host, &Role::MenuItem, "à")?,
            bounds(&host, &Role::MenuItem, "á")?,
        ];
        assert!(near_length(strip.x, key.x), "{direction:?}: {strip:?}");
        assert!(letters[0].x < letters[1].x, "{direction:?}: {letters:?}");
        shown.push((preview, strip, letters));
    }
    assert_eq!(shown[0], shown[1]);
    Ok(())
}

#[test]
fn labels_and_hints_read_left_to_right_where_their_keys_lie_under_a_right_to_left_platform()
-> Result<(), TestError> {
    let layout = mirrored_glyph_layout();
    let left_to_right = host_in(LayoutDirection::LeftToRight, vec![layout])?;
    let right_to_left = host_in(LayoutDirection::RightToLeft, vec![layout])?;
    for text in [MIRRORED_GLYPH, "1"] {
        let painted = painted_text(&right_to_left, text, LayoutDirection::LeftToRight);
        assert_eq!(painted.len(), 1, "{text} is painted left to right once");
        assert_eq!(
            painted,
            painted_text(&left_to_right, text, LayoutDirection::LeftToRight)
        );
    }
    let hint = painted_text(&right_to_left, "1", LayoutDirection::LeftToRight)[0];
    let key = bounds(&right_to_left, &Role::Button, "q")?;
    assert!(
        hint.x > key.center().x,
        "{hint:?} in the right half of {key:?}"
    );
    Ok(())
}

#[test]
fn the_list_of_layouts_reads_in_the_direction_of_the_platform() -> Result<(), TestError> {
    let layouts = vec![
        named("xx-first", "First", "Lettered"),
        named("xx-second", "Second", "Numbered"),
    ];
    let indent = LIST_PADDING + HEADING_INDENT;
    for direction in LayoutDirection::ALL {
        let mut host = host_in(direction, layouts.clone())?;
        long_press(&mut host, "Switch layout")?;
        let list = bounds(&host, &Role::Menu, "Keyboard layouts")?;
        let [name, arrangement, heading] = ["First", "Lettered", "Keyboard layouts"].map(|text| {
            let inside: Vec<Rect> = (painted_text(&host, text, LayoutDirection::LeftToRight)
                .into_iter())
            .filter(|rect| list.contains(rect.center()))
            .collect();
            assert_eq!(inside.len(), 1, "{direction:?}: {text} in {list:?}");
            inside[0]
        });
        match direction {
            LayoutDirection::LeftToRight => {
                assert!(name.x < arrangement.x, "{name:?} {arrangement:?}");
                assert!(near_length(heading.x, list.x + indent), "{heading:?}");
            }
            LayoutDirection::RightToLeft => {
                assert!(name.x > arrangement.x, "{name:?} {arrangement:?}");
                let end = list.x + list.width - indent;
                assert!(near_length(heading.x + heading.width, end), "{heading:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn the_action_key_shows_its_icon_at_the_start_of_the_platform_reading_direction()
-> Result<(), TestError> {
    for direction in LayoutDirection::ALL {
        let marked = KeyboardSettings {
            icons: KeyboardIcons {
                enter: &MARK,
                ..ICONS
            },
            ..settings()
        };
        let mut host = Host::new(marked)?;
        host.platform(|facts| facts.layout_direction = direction);
        host.start(TextHints::default(), "")?;
        let key = bounds(&host, &Role::Button, "Enter")?;
        let words: Vec<Rect> = (word_bounds(&host.scene, "Enter").into_iter())
            .filter(|word| key.contains(word.center()))
            .collect();
        let icons: Vec<Point> = (icon_starts(&host.scene).into_iter())
            .filter(|icon| key.contains(*icon))
            .collect();
        assert_eq!(words.len(), 1, "{direction:?}: {words:?} in {key:?}");
        assert_eq!(icons.len(), 1, "{direction:?}: {icons:?} in {key:?}");
        let (word, icon) = (words[0], icons[0]);
        match direction {
            LayoutDirection::LeftToRight => assert!(icon.x < word.x, "{icon:?} {word:?}"),
            LayoutDirection::RightToLeft => {
                assert!(icon.x > word.x + word.width, "{icon:?} {word:?}");
            }
        }
    }
    Ok(())
}
