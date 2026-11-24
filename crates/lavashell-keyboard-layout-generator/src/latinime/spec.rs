// SPDX-License-Identifier: GPL-3.0-only
use lavashell_keyboard_layout::Percent;
use winnow::ascii::digit1;
use winnow::combinator::{alt, delimited, eof, opt, preceded, repeat, separated, terminated};
use winnow::error::ContextError;
use winnow::token::{any, none_of, rest, take, take_till, take_while};
use winnow::{Parser, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grammar {
    StringResource,
    TextReferences,
    MoreKeys,
    KeySpec,
    HintLabel,
    Width,
    Names,
    ExtraValue,
    LocaleAndExtraValue,
}

#[derive(Debug, thiserror::Error)]
#[error("{text:?} breaks the LatinIME grammar of {grammar:?} at byte {offset}")]
pub struct GrammarError {
    grammar: Grammar,
    text: String,
    offset: usize,
}

fn parse_all<'i, O>(
    grammar: Grammar,
    text: &'i str,
    mut parser: impl Parser<&'i str, O, ContextError>,
) -> std::result::Result<O, GrammarError> {
    parser.parse(text).map_err(|error| GrammarError {
        grammar,
        text: text.to_owned(),
        offset: error.offset(),
    })
}

fn java_escape(input: &mut &str) -> Result<char> {
    preceded(
        '\\',
        alt((
            '\\'.value('\\'),
            '"'.value('"'),
            '\''.value('\''),
            'n'.value('\n'),
            't'.value('\t'),
            preceded(
                'u',
                take(4_usize)
                    .try_map(|digits| u32::from_str_radix(digits, 16))
                    .verify_map(char::from_u32),
            ),
        )),
    )
    .parse_next(input)
}

pub fn string_resource(value: &str) -> std::result::Result<String, GrammarError> {
    let quoted = delimited(
        '"',
        repeat(0.., alt((java_escape, none_of(['\\', '"'])))),
        ('"', eof),
    );
    let plain = terminated(repeat(0.., alt((java_escape, none_of('\\')))), eof);
    parse_all(Grammar::StringResource, value, alt((quoted, plain)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextPiece<'a> {
    Literal(&'a str),
    Reference(&'a str),
}

fn resource_name<'i>(input: &mut &'i str) -> Result<&'i str> {
    take_while(1.., ('a'..='z', '0'..='9', '_')).parse_next(input)
}

fn escaped<'i>(input: &mut &'i str) -> Result<&'i str> {
    ('\\', any).take().parse_next(input)
}

pub fn text_pieces(text: &str) -> std::result::Result<Vec<TextPiece<'_>>, GrammarError> {
    let piece = alt((
        preceded("!text/", resource_name).map(TextPiece::Reference),
        escaped.map(TextPiece::Literal),
        take_till(1.., ['\\', '!']).map(TextPiece::Literal),
        "!".map(TextPiece::Literal),
    ));
    parse_all(Grammar::TextReferences, text, repeat(0.., piece))
}

pub fn more_key_pieces(text: &str) -> std::result::Result<Vec<&str>, GrammarError> {
    let piece = repeat::<_, _, (), _, _>(0.., alt((escaped, take_till(1.., ['\\', ','])))).take();
    parse_all(Grammar::MoreKeys, text, separated(0.., piece, ','))
}

pub fn listed_names(text: &str) -> std::result::Result<Vec<&str>, GrammarError> {
    parse_all(
        Grammar::Names,
        text,
        separated(1.., take_till(1.., '|'), '|'),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtraValue<'a> {
    pub keyboard_layout_set: Option<&'a str>,
}

pub fn extra_value(text: &str) -> std::result::Result<ExtraValue<'_>, GrammarError> {
    let entry = (
        take_till(1.., [',', '=']),
        opt(preceded('=', take_till(0.., ','))),
    );
    let entries: Vec<(&str, Option<&str>)> =
        parse_all(Grammar::ExtraValue, text, separated(0.., entry, ','))?;
    Ok(ExtraValue {
        keyboard_layout_set: (entries.into_iter())
            .find(|(name, _)| *name == "KeyboardLayoutSet")
            .and_then(|(_, value)| value),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocaleAndExtraValue<'a> {
    pub locale_code: &'a str,
    pub extra_value: &'a str,
}

pub fn locale_and_extra_value(
    text: &str,
) -> std::result::Result<LocaleAndExtraValue<'_>, GrammarError> {
    let pair = (take_till(1.., ':'), preceded(':', rest)).map(|(locale_code, extra_value)| {
        LocaleAndExtraValue {
            locale_code,
            extra_value,
        }
    });
    parse_all(Grammar::LocaleAndExtraValue, text, pair)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Face {
    Label(String),
    Icon(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Text(String),
    Code(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeySpec {
    pub face: Face,
    pub output: Option<Output>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoreKeyEntry {
    PopupArrangement,
    Key(KeySpec),
}

fn unescaped(input: &mut &str) -> Result<char> {
    preceded('\\', any).parse_next(input)
}

fn key_spec(input: &mut &str) -> Result<KeySpec> {
    let face = alt((
        preceded("!icon/", resource_name).map(|name| Face::Icon(name.to_owned())),
        repeat(1.., alt((unescaped, none_of(['\\', '|'])))).map(Face::Label),
    ));
    let output = opt(preceded(
        '|',
        alt((
            preceded("!code/", resource_name).map(|name| Output::Code(name.to_owned())),
            repeat(1.., alt((unescaped, none_of('\\')))).map(Output::Text),
        )),
    ));
    let sole_bar = ("|", eof).map(|_| KeySpec {
        face: Face::Label("|".to_owned()),
        output: None,
    });
    let spec = terminated((face, output), eof).map(|(face, output)| KeySpec { face, output });
    alt((sole_bar, spec)).parse_next(input)
}

pub fn parse_key_spec(spec: &str) -> std::result::Result<KeySpec, GrammarError> {
    parse_all(Grammar::KeySpec, spec, key_spec)
}

pub fn parse_hint_label(text: &str) -> std::result::Result<String, GrammarError> {
    let label = repeat(0.., alt((unescaped, none_of('\\'))));
    parse_all(Grammar::HintLabel, text, terminated(label, eof))
}

pub fn parse_more_key(piece: &str) -> std::result::Result<MoreKeyEntry, GrammarError> {
    let arrangement = (
        '!',
        take_while(1.., char::is_alphabetic),
        '!',
        take_while(0.., |c: char| c.is_ascii_digit()),
        eof,
    );
    let entry = alt((
        arrangement.value(MoreKeyEntry::PopupArrangement),
        key_spec.map(MoreKeyEntry::Key),
    ));
    parse_all(Grammar::KeySpec, piece, entry)
}

fn percent(input: &mut &str) -> Result<Percent> {
    let one = Percent::from_percent(1).ten_thousandths();
    let whole = digit1.try_map(str::parse::<i32>);
    let fraction = take_while(1.., |c: char| c.is_ascii_digit()).verify_map(|digits: &str| {
        let missing = Percent::DECIMALS.checked_sub(u32::try_from(digits.len()).ok()?)?;
        digits.parse::<i32>().ok()?.checked_mul(10_i32.pow(missing))
    });
    (opt('-'), whole, opt(preceded('.', fraction)), "%p")
        .verify_map(|(minus, whole, fraction, _)| {
            let magnitude = whole.checked_mul(one)?.checked_add(fraction.unwrap_or(0))?;
            Some(Percent::from_ten_thousandths(if minus.is_some() {
                -magnitude
            } else {
                magnitude
            }))
        })
        .parse_next(input)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Width {
    Share(Percent),
    FillRight,
}

pub fn parse_width(text: &str) -> std::result::Result<Width, GrammarError> {
    let width = alt((
        "fillRight".value(Width::FillRight),
        percent.map(Width::Share),
    ));
    parse_all(Grammar::Width, text, terminated(width, eof))
}

pub fn parse_position(text: &str) -> std::result::Result<Percent, GrammarError> {
    parse_all(Grammar::Width, text, terminated(percent, eof))
}

#[cfg(test)]
mod tests;
