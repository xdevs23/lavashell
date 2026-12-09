// SPDX-License-Identifier: GPL-3.0-only
use accesskit::Role;

// https://www.w3.org/TR/2023/REC-wai-aria-1.2-20230606/#role_definitions
// https://www.w3.org/TR/2018/REC-graphics-aria-1.0-20181002/#role_definitions
// https://www.w3.org/TR/2025/REC-dpub-aria-1.1-20250612/#role_definitions
pub(super) fn aria_role(role: Role) -> Option<&'static str> {
    landmark_role(role)
        .or_else(|| widget_role(role))
        .or_else(|| structure_role(role))
        .or_else(|| digital_publishing_role(role))
}

fn landmark_role(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::Banner | Role::Header => "banner",
        Role::Complementary => "complementary",
        Role::ContentInfo | Role::Footer => "contentinfo",
        Role::Form => "form",
        Role::Main => "main",
        Role::Navigation => "navigation",
        Role::Region => "region",
        Role::Search => "search",
        _ => return None,
    })
}

fn widget_role(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::Button | Role::DefaultButton | Role::DisclosureTriangle => "button",
        Role::CheckBox => "checkbox",
        Role::ComboBox | Role::EditableComboBox => "combobox",
        Role::Grid | Role::ListGrid => "grid",
        Role::GridCell => "gridcell",
        Role::Link => "link",
        Role::ListBox | Role::MenuListPopup => "listbox",
        Role::ListBoxOption | Role::MenuListOption => "option",
        Role::Menu => "menu",
        Role::MenuBar => "menubar",
        Role::MenuItem => "menuitem",
        Role::MenuItemCheckBox => "menuitemcheckbox",
        Role::MenuItemRadio => "menuitemradio",
        Role::NumberInput | Role::SpinButton => "spinbutton",
        Role::ProgressIndicator => "progressbar",
        Role::RadioButton => "radio",
        Role::RadioGroup => "radiogroup",
        Role::ScrollBar => "scrollbar",
        Role::SearchInput => "searchbox",
        Role::Slider => "slider",
        Role::Splitter => "separator",
        Role::Switch => "switch",
        Role::Tab => "tab",
        Role::TabList => "tablist",
        Role::TabPanel => "tabpanel",
        Role::TextInput
        | Role::MultilineTextInput
        | Role::DateInput
        | Role::DateTimeInput
        | Role::WeekInput
        | Role::MonthInput
        | Role::TimeInput
        | Role::EmailInput
        | Role::PasswordInput
        | Role::PhoneNumberInput
        | Role::UrlInput => "textbox",
        Role::Toolbar => "toolbar",
        Role::Tooltip => "tooltip",
        Role::Tree => "tree",
        Role::TreeGrid => "treegrid",
        Role::TreeItem => "treeitem",
        _ => return None,
    })
}

fn structure_role(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::Alert => "alert",
        Role::AlertDialog => "alertdialog",
        Role::Application => "application",
        Role::Article => "article",
        Role::Blockquote => "blockquote",
        Role::Caption => "caption",
        Role::Cell => "cell",
        Role::Code => "code",
        Role::ColumnHeader => "columnheader",
        Role::ContentDeletion => "deletion",
        Role::ContentInsertion => "insertion",
        Role::Definition => "definition",
        Role::Dialog => "dialog",
        Role::Document => "document",
        Role::Emphasis => "emphasis",
        Role::Feed => "feed",
        Role::Figure => "figure",
        Role::Group | Role::Details | Role::Pane => "group",
        Role::Heading => "heading",
        Role::Image => "img",
        Role::List => "list",
        Role::ListItem => "listitem",
        Role::Log => "log",
        Role::Marquee => "marquee",
        Role::Math => "math",
        Role::Meter => "meter",
        Role::Note => "note",
        Role::Paragraph => "paragraph",
        Role::Row => "row",
        Role::RowGroup => "rowgroup",
        Role::RowHeader => "rowheader",
        Role::Status => "status",
        Role::Strong => "strong",
        Role::Table => "table",
        Role::Term => "term",
        Role::Time => "time",
        Role::Timer => "timer",
        Role::GraphicsDocument | Role::SvgRoot => "graphics-document",
        Role::GraphicsObject => "graphics-object",
        Role::GraphicsSymbol => "graphics-symbol",
        _ => return None,
    })
}

fn digital_publishing_role(role: Role) -> Option<&'static str> {
    Some(match role {
        Role::DocAbstract => "doc-abstract",
        Role::DocAcknowledgements => "doc-acknowledgments",
        Role::DocAfterword => "doc-afterword",
        Role::DocAppendix => "doc-appendix",
        Role::DocBackLink => "doc-backlink",
        Role::DocBiblioEntry => "doc-biblioentry",
        Role::DocBibliography => "doc-bibliography",
        Role::DocBiblioRef => "doc-biblioref",
        Role::DocChapter => "doc-chapter",
        Role::DocColophon => "doc-colophon",
        Role::DocConclusion => "doc-conclusion",
        Role::DocCover => "doc-cover",
        Role::DocCredit => "doc-credit",
        Role::DocCredits => "doc-credits",
        Role::DocDedication => "doc-dedication",
        Role::DocEndnote => "doc-endnote",
        Role::DocEndnotes => "doc-endnotes",
        Role::DocEpigraph => "doc-epigraph",
        Role::DocEpilogue => "doc-epilogue",
        Role::DocErrata => "doc-errata",
        Role::DocExample => "doc-example",
        Role::DocFootnote => "doc-footnote",
        Role::DocForeword => "doc-foreword",
        Role::DocGlossary => "doc-glossary",
        Role::DocGlossRef => "doc-glossref",
        Role::DocIndex => "doc-index",
        Role::DocIntroduction => "doc-introduction",
        Role::DocNoteRef => "doc-noteref",
        Role::DocNotice => "doc-notice",
        Role::DocPageBreak => "doc-pagebreak",
        Role::DocPageFooter => "doc-pagefooter",
        Role::DocPageHeader => "doc-pageheader",
        Role::DocPageList => "doc-pagelist",
        Role::DocPart => "doc-part",
        Role::DocPreface => "doc-preface",
        Role::DocPrologue => "doc-prologue",
        Role::DocPullquote => "doc-pullquote",
        Role::DocQna => "doc-qna",
        Role::DocSubtitle => "doc-subtitle",
        Role::DocTip => "doc-tip",
        Role::DocToc => "doc-toc",
        _ => return None,
    })
}
