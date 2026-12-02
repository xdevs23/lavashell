// SPDX-License-Identifier: GPL-3.0-only
use crate::logical::round_to_i32;
use crate::sctk;
use lavashell_core::geometry::Rect;
use lavashell_core::input_method::{
    Capitalization, FieldPresses, FieldText, SessionId, SurroundingText, TextPurpose, TextSession,
};
use sctk::reexports::protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ChangeCause, ContentHint, ContentPurpose, ZwpTextInputV3,
};

// https://docs.rs/crate/wayland-protocols/0.32.13/source/protocols/unstable/text-input/text-input-unstable-v3.xml#L143-L146
const SURROUNDING_TEXT_BYTES: usize = 4000;

#[derive(PartialEq)]
pub(super) struct SentState {
    session: SessionId,
    presses: FieldPresses,
    content: ContentType,
    cursor: Option<CursorRectangle>,
    surrounding: Option<SurroundingText>,
}

impl SentState {
    pub fn of(session: &TextSession) -> Self {
        let surrounding = match &session.text {
            FieldText::Surrounding(surrounding) => Some(surrounding.within(SURROUNDING_TEXT_BYTES)),
            FieldText::Protected | FieldText::Unknown => None,
        };
        Self {
            session: session.id,
            presses: session.presses,
            content: ContentType::of(session),
            cursor: session.caret_rect.and_then(CursorRectangle::of),
            surrounding,
        }
    }

    pub fn continues(&self, next: &Self) -> bool {
        (self.session, self.presses) == (next.session, next.presses)
    }

    pub fn send_all(&self, object: &ZwpTextInputV3) {
        self.content.send(object);
        if let Some(cursor) = self.cursor {
            cursor.send(object);
        }
        if let Some(surrounding) = &self.surrounding {
            send_surrounding(surrounding, object);
        }
    }

    pub fn send_changes(&self, sent: &Self, cause: Option<ChangeCause>, object: &ZwpTextInputV3) {
        if self.content != sent.content {
            self.content.send(object);
        }
        if self.cursor != sent.cursor
            && let Some(cursor) = self.cursor
        {
            cursor.send(object);
        }
        if self.surrounding != sent.surrounding
            && let Some(surrounding) = &self.surrounding
        {
            send_surrounding(surrounding, object);
            if let Some(cause) = cause {
                object.set_text_change_cause(cause);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct ContentType {
    hint: ContentHint,
    purpose: ContentPurpose,
}

impl ContentType {
    fn of(session: &TextSession) -> Self {
        let capitalization = match session.hints.capitalization {
            Capitalization::None => ContentHint::empty(),
            Capitalization::Sentences => ContentHint::AutoCapitalization,
            Capitalization::Words => ContentHint::Titlecase,
            Capitalization::Characters => ContentHint::Uppercase,
        };
        let lines = if session.multiline {
            ContentHint::Multiline
        } else {
            ContentHint::empty()
        };
        let (privacy, purpose) = match session.text {
            FieldText::Protected => (
                ContentHint::HiddenText | ContentHint::SensitiveData,
                ContentPurpose::Password,
            ),
            FieldText::Unknown | FieldText::Surrounding(_) => {
                (ContentHint::empty(), content_purpose(session.hints.purpose))
            }
        };
        Self {
            hint: capitalization | lines | privacy,
            purpose,
        }
    }

    fn send(self, object: &ZwpTextInputV3) {
        object.set_content_type(self.hint, self.purpose);
    }
}

fn content_purpose(purpose: TextPurpose) -> ContentPurpose {
    match purpose {
        TextPurpose::Text => ContentPurpose::Normal,
        TextPurpose::Number => ContentPurpose::Number,
        TextPurpose::Phone => ContentPurpose::Phone,
        TextPurpose::Email => ContentPurpose::Email,
        TextPurpose::Url => ContentPurpose::Url,
    }
}

#[derive(Clone, Copy, PartialEq)]
struct CursorRectangle {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl CursorRectangle {
    fn of(caret: Rect) -> Option<Self> {
        let rectangle = Self {
            x: round_to_i32(caret.x)?,
            y: round_to_i32(caret.y)?,
            width: round_to_i32(caret.width)?.max(0),
            height: round_to_i32(caret.height)?.max(0),
        };
        Some(rectangle)
    }

    fn send(self, object: &ZwpTextInputV3) {
        object.set_cursor_rectangle(self.x, self.y, self.width, self.height);
    }
}

fn send_surrounding(surrounding: &SurroundingText, object: &ZwpTextInputV3) {
    match (
        i32::try_from(surrounding.cursor()),
        i32::try_from(surrounding.anchor()),
    ) {
        (Ok(cursor), Ok(anchor)) => {
            object.set_surrounding_text(surrounding.text().to_owned(), cursor, anchor);
        }
        (Err(beyond), _) | (_, Err(beyond)) => {
            log::warn!("the surrounding text does not fit the protocol: {beyond}");
        }
    }
}
