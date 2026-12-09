// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod view_input_method;

use crate::host_jni::{object_of, static_int_of};
use jni::objects::{JObject, JString};
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{
    CursorUpdates, EditedText, EditorAction, EditorSettings, ImeEdit, InputClass, InputFlag,
    NumberFlag, NumberVariation, TextSlice, TextVariation,
};
use lavashell_core::FlagSet;
use lavashell_core::input_method::TextAction;
use std::num::TryFromIntError;
use std::ops::Range;

pub use view_input_method::{ViewInputMethod, ViewInputMethodError};

const INPUT_TYPE: &JNIStr = jni_str!("android/text/InputType");
const EDITOR_INFO: &JNIStr = jni_str!("android/view/inputmethod/EditorInfo");
const INPUT_CONNECTION: &JNIStr = jni_str!("android/view/inputmethod/InputConnection");
const EXTRACTED_TEXT: &JNIStr = jni_str!("android/view/inputmethod/ExtractedText");
const SURROUNDING_TEXT: &JNIStr = jni_str!("android/view/inputmethod/SurroundingText");
const TEXT_UTILS: &JNIStr = jni_str!("android/text/TextUtils");

const WHOLE_TEXT_CHANGED: jint = -1;
const UNKNOWN_SELECTION: jint = -1;

#[derive(Debug, thiserror::Error)]
pub enum TextInputBindingError {
    #[error("the input method sent null instead of text")]
    NullText,
    #[error("cannot read the text that the input method sent")]
    ReadText(#[source] jni::errors::Error),
    #[error("cannot read the constants for the input types and the editor settings")]
    ReadConstants(#[source] jni::errors::Error),
    #[error("the editor settings to fill are null")]
    NullEditorInfo,
    #[error("cannot fill the editor settings for the input method")]
    FillEditorInfo(#[source] jni::errors::Error),
    #[error("cannot build the answer to the input method")]
    BuildAnswer(#[source] jni::errors::Error),
    #[error(
        "the UTF-16 offset {offset} is larger than the largest offset the input method supports"
    )]
    OffsetTooLarge {
        offset: u32,
        #[source]
        failure: TryFromIntError,
    },
}

pub fn fill_editor_info(
    env: &mut Env<'_>,
    settings: &EditorSettings,
    info: &JObject<'_>,
) -> Result<(), TextInputBindingError> {
    if info.as_raw().is_null() {
        return Err(TextInputBindingError::NullEditorInfo);
    }
    let selection = match &settings.initial_text {
        Some(initial) => offsets_of(&initial.utf16_selection)?,
        None => UNKNOWN_SELECTION..UNKNOWN_SELECTION,
    };
    let input_type = input_type_of(env, settings).map_err(TextInputBindingError::ReadConstants)?;
    let ime_options = static_int_of(env, EDITOR_INFO, action_field(settings.action))
        .map_err(TextInputBindingError::ReadConstants)?;
    write_editor_info(
        env,
        info,
        &EditorFields {
            input_type,
            ime_options,
            selection,
            text: (settings.initial_text.as_ref()).map(|initial| initial.text.as_str()),
        },
    )
    .map_err(TextInputBindingError::FillEditorInfo)
}

struct EditorFields<'settings> {
    input_type: jint,
    ime_options: jint,
    selection: Range<jint>,
    text: Option<&'settings str>,
}

fn write_editor_info(
    env: &mut Env<'_>,
    info: &JObject<'_>,
    fields: &EditorFields<'_>,
) -> jni::errors::Result<()> {
    let ints = [
        (jni_str!("inputType"), fields.input_type),
        (jni_str!("imeOptions"), fields.ime_options),
        (jni_str!("initialSelStart"), fields.selection.start),
        (jni_str!("initialSelEnd"), fields.selection.end),
    ];
    for (field, value) in ints {
        env.set_field(info, field, jni_sig!("I"), JValue::Int(value))?;
    }
    let Some(text) = fields.text else {
        return Ok(());
    };
    let text = env.new_string(text)?;
    let caps_mode = caps_mode_at(
        env,
        &text,
        fields.selection.start.min(fields.selection.end),
        fields.input_type,
    )?;
    env.set_field(
        info,
        jni_str!("initialCapsMode"),
        jni_sig!("I"),
        JValue::Int(caps_mode),
    )?;
    (env.call_method(
        info,
        jni_str!("setInitialSurroundingText"),
        jni_sig!("(Ljava/lang/CharSequence;)V"),
        &[JValue::Object(&text)],
    ))
    .and_then(JValueOwned::v)
}

fn input_type_of(env: &mut Env<'_>, settings: &EditorSettings) -> jni::errors::Result<jint> {
    input_type_fields(settings.class)
        .into_iter()
        .try_fold(0, |input_type, field| {
            Ok(input_type | static_int_of(env, INPUT_TYPE, field)?)
        })
}

fn input_type_fields(class: InputClass) -> Vec<&'static JNIStr> {
    match class {
        InputClass::Text { variation, flags } => {
            [jni_str!("TYPE_CLASS_TEXT"), text_variation_field(variation)]
                .into_iter()
                .chain(flags.iter().map(text_flag_field))
                .collect()
        }
        InputClass::Number { variation, flags } => [
            jni_str!("TYPE_CLASS_NUMBER"),
            number_variation_field(variation),
        ]
        .into_iter()
        .chain(flags.iter().map(number_flag_field))
        .collect(),
        InputClass::Phone => vec![jni_str!("TYPE_CLASS_PHONE")],
    }
}

fn text_variation_field(variation: TextVariation) -> &'static JNIStr {
    match variation {
        TextVariation::Normal => jni_str!("TYPE_TEXT_VARIATION_NORMAL"),
        TextVariation::EmailAddress => jni_str!("TYPE_TEXT_VARIATION_EMAIL_ADDRESS"),
        TextVariation::Uri => jni_str!("TYPE_TEXT_VARIATION_URI"),
        TextVariation::Password => jni_str!("TYPE_TEXT_VARIATION_PASSWORD"),
    }
}

fn number_variation_field(variation: NumberVariation) -> &'static JNIStr {
    match variation {
        NumberVariation::Normal => jni_str!("TYPE_NUMBER_VARIATION_NORMAL"),
        NumberVariation::Password => jni_str!("TYPE_NUMBER_VARIATION_PASSWORD"),
    }
}

fn text_flag_field(flag: InputFlag) -> &'static JNIStr {
    match flag {
        InputFlag::MultiLine => jni_str!("TYPE_TEXT_FLAG_MULTI_LINE"),
        InputFlag::CapSentences => jni_str!("TYPE_TEXT_FLAG_CAP_SENTENCES"),
        InputFlag::CapWords => jni_str!("TYPE_TEXT_FLAG_CAP_WORDS"),
        InputFlag::CapCharacters => jni_str!("TYPE_TEXT_FLAG_CAP_CHARACTERS"),
        InputFlag::NoSuggestions => jni_str!("TYPE_TEXT_FLAG_NO_SUGGESTIONS"),
    }
}

fn number_flag_field(flag: NumberFlag) -> &'static JNIStr {
    match flag {
        NumberFlag::Signed => jni_str!("TYPE_NUMBER_FLAG_SIGNED"),
        NumberFlag::Decimal => jni_str!("TYPE_NUMBER_FLAG_DECIMAL"),
    }
}

fn action_field(action: EditorAction) -> &'static JNIStr {
    match action {
        EditorAction::Unspecified => jni_str!("IME_ACTION_UNSPECIFIED"),
        EditorAction::NoEnterAction => jni_str!("IME_FLAG_NO_ENTER_ACTION"),
        EditorAction::Search => jni_str!("IME_ACTION_SEARCH"),
        EditorAction::Done => jni_str!("IME_ACTION_DONE"),
        EditorAction::Next => jni_str!("IME_ACTION_NEXT"),
        EditorAction::Go => jni_str!("IME_ACTION_GO"),
        EditorAction::Send => jni_str!("IME_ACTION_SEND"),
    }
}

pub fn commit_text_of(
    env: &mut Env<'_>,
    text: &JObject<'_>,
    new_cursor: jint,
) -> Result<ImeEdit, TextInputBindingError> {
    Ok(ImeEdit::CommitText {
        text: text_of(env, text)?,
        new_cursor,
    })
}

pub fn set_composing_text_of(
    env: &mut Env<'_>,
    text: &JObject<'_>,
    new_cursor: jint,
) -> Result<ImeEdit, TextInputBindingError> {
    Ok(ImeEdit::SetComposingText {
        text: text_of(env, text)?,
        new_cursor,
    })
}

#[must_use]
pub fn set_composing_region_of(start: jint, end: jint) -> ImeEdit {
    ImeEdit::SetComposingRegion(start.max(0).unsigned_abs()..end.max(0).unsigned_abs())
}

#[must_use]
pub fn finish_composing_text() -> ImeEdit {
    ImeEdit::FinishComposingText
}

#[must_use]
pub fn delete_surrounding_of(before: jint, after: jint) -> Option<ImeEdit> {
    let (before, after) = lengths_of(before, after)?;
    Some(ImeEdit::DeleteSurrounding { before, after })
}

#[must_use]
pub fn delete_surrounding_in_code_points_of(before: jint, after: jint) -> Option<ImeEdit> {
    let (before, after) = lengths_of(before, after)?;
    Some(ImeEdit::DeleteSurroundingInCodePoints { before, after })
}

#[must_use]
pub fn set_selection_of(start: jint, end: jint) -> Option<ImeEdit> {
    let (start, end) = lengths_of(start, end)?;
    Some(ImeEdit::SetSelection(start..end))
}

pub fn editor_action_of(
    env: &mut Env<'_>,
    action: jint,
) -> Result<Option<ImeEdit>, TextInputBindingError> {
    let read = |env: &mut Env<'_>, field| {
        static_int_of(env, EDITOR_INFO, field).map_err(TextInputBindingError::ReadConstants)
    };
    let action = action & read(env, jni_str!("IME_MASK_ACTION"))?;
    for candidate in TextAction::ALL {
        if read(env, action_field(EditorAction::from(candidate)))? == action {
            return Ok(Some(ImeEdit::PerformEditorAction(candidate)));
        }
    }
    Ok(None)
}

#[must_use]
pub fn begin_batch_edit() -> ImeEdit {
    ImeEdit::BeginBatchEdit
}

#[must_use]
pub fn end_batch_edit() -> ImeEdit {
    ImeEdit::EndBatchEdit
}

pub fn cursor_updates_of(env: &mut Env<'_>, mode: jint) -> Result<ImeEdit, TextInputBindingError> {
    let mut requested = |field| {
        static_int_of(env, INPUT_CONNECTION, field)
            .map(|bit| mode & bit != 0)
            .map_err(TextInputBindingError::ReadConstants)
    };
    Ok(ImeEdit::RequestCursorUpdates(CursorUpdates {
        immediate: requested(jni_str!("CURSOR_UPDATE_IMMEDIATE"))?,
        monitor: requested(jni_str!("CURSOR_UPDATE_MONITOR"))?,
    }))
}

pub fn surrounding_text_object_of<'local>(
    env: &mut Env<'local>,
    slice: &TextSlice<'_>,
) -> Result<JObject<'local>, TextInputBindingError> {
    let selection = offsets_of(&slice.selection)?;
    let offset = offset_of(slice.offset)?;
    let build = |env: &mut Env<'local>| {
        let text = env.new_string(slice.text)?;
        env.new_object(
            SURROUNDING_TEXT,
            jni_sig!("(Ljava/lang/CharSequence;III)V"),
            &[
                JValue::Object(&text),
                JValue::Int(selection.start),
                JValue::Int(selection.end),
                JValue::Int(offset),
            ],
        )
    };
    build(env).map_err(TextInputBindingError::BuildAnswer)
}

pub fn extracted_text_object_of<'local>(
    env: &mut Env<'local>,
    slice: &TextSlice<'_>,
    class: InputClass,
) -> Result<JObject<'local>, TextInputBindingError> {
    let selection = offsets_of(&slice.selection)?;
    let offset = offset_of(slice.offset)?;
    let build = |env: &mut Env<'local>| {
        let single_line = if class.is_multiline() {
            0
        } else {
            static_int_of(env, EXTRACTED_TEXT, jni_str!("FLAG_SINGLE_LINE"))?
        };
        let extracted = env.new_object(EXTRACTED_TEXT, jni_sig!("()V"), &[])?;
        let text = env.new_string(slice.text)?;
        env.set_field(
            &extracted,
            jni_str!("text"),
            jni_sig!("Ljava/lang/CharSequence;"),
            JValue::Object(&text),
        )?;
        let ints = [
            (jni_str!("startOffset"), offset),
            (jni_str!("partialStartOffset"), WHOLE_TEXT_CHANGED),
            (jni_str!("partialEndOffset"), WHOLE_TEXT_CHANGED),
            (jni_str!("selectionStart"), selection.start),
            (jni_str!("selectionEnd"), selection.end),
            (jni_str!("flags"), single_line),
        ];
        for (field, value) in ints {
            env.set_field(&extracted, field, jni_sig!("I"), JValue::Int(value))?;
        }
        Ok(extracted)
    };
    build(env).map_err(TextInputBindingError::BuildAnswer)
}

pub fn caps_mode_of(
    env: &mut Env<'_>,
    edited: &EditedText,
    requested: jint,
) -> Result<jint, TextInputBindingError> {
    let selection = edited.selection();
    let cursor = offset_of(selection.start.min(selection.end))?;
    let read = |env: &mut Env<'_>| {
        let text = env.new_string(edited.text())?;
        caps_mode_at(env, &text, cursor, requested)
    };
    read(env).map_err(TextInputBindingError::BuildAnswer)
}

fn caps_mode_at(
    env: &mut Env<'_>,
    text: &JString<'_>,
    offset: jint,
    requested: jint,
) -> jni::errors::Result<jint> {
    (env.call_static_method(
        TEXT_UTILS,
        jni_str!("getCapsMode"),
        jni_sig!("(Ljava/lang/CharSequence;II)I"),
        &[
            JValue::Object(text),
            JValue::Int(offset),
            JValue::Int(requested),
        ],
    ))
    .and_then(JValueOwned::i)
}

fn text_of(env: &mut Env<'_>, text: &JObject<'_>) -> Result<String, TextInputBindingError> {
    if text.as_raw().is_null() {
        return Err(TextInputBindingError::NullText);
    }
    let read = |env: &mut Env<'_>| {
        let string = object_of(
            env,
            text,
            jni_str!("toString"),
            jni_sig!("()Ljava/lang/String;"),
        )?;
        env.cast_local::<JString>(string)?.try_to_string(env)
    };
    read(env).map_err(TextInputBindingError::ReadText)
}

fn lengths_of(first: jint, second: jint) -> Option<(u32, u32)> {
    Some((u32::try_from(first).ok()?, u32::try_from(second).ok()?))
}

fn offset_of(offset: u32) -> Result<jint, TextInputBindingError> {
    jint::try_from(offset)
        .map_err(|failure| TextInputBindingError::OffsetTooLarge { offset, failure })
}

fn offsets_of(range: &Range<u32>) -> Result<Range<jint>, TextInputBindingError> {
    Ok(offset_of(range.start)?..offset_of(range.end)?)
}
