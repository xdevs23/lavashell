// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::host_jni::{int_of, object_of};
use jni::objects::{JObject, JString};
use jni::refs::Global;
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{ClipOffer, ClipText};

const CLIP_DESCRIPTION: &JNIStr = jni_str!("android/content/ClipDescription");
const TEXT_MIME_TYPE_FIELDS: [&JNIStr; 4] = [
    jni_str!("MIMETYPE_TEXT_PLAIN"),
    jni_str!("MIMETYPE_TEXT_HTML"),
    jni_str!("MIMETYPE_TEXT_URILIST"),
    jni_str!("MIMETYPE_TEXT_INTENT"),
];
const OPEN_TYPED_ASSET: MethodSignature<'static, 'static> = jni_sig!(
    "(Landroid/net/Uri;Ljava/lang/String;Landroid/os/Bundle;)Landroid/content/res/AssetFileDescriptor;"
);
const REFERENCES_PER_MIME_TYPE: usize = 1;
const FIRST_ITEM: jint = 0;

pub(crate) fn clip_offer_of(
    env: &mut Env<'_>,
    description: &JObject<'_>,
) -> jni::errors::Result<ClipOffer> {
    let text_types = (TEXT_MIME_TYPE_FIELDS.into_iter())
        .map(|field| static_string_of(env, CLIP_DESCRIPTION, field))
        .collect::<jni::errors::Result<Vec<_>>>()?;
    let count = int_of(env, description, jni_str!("getMimeTypeCount"))?;
    let mut offer = ClipOffer {
        text: false,
        stream_types: Vec::new(),
    };
    for index in 0..count {
        let mime_type = mime_type_at(env, description, index)?;
        if text_types.contains(&mime_type) {
            offer.text = true;
        } else if !offer.stream_types.contains(&mime_type) {
            offer.stream_types.push(mime_type);
        }
    }
    Ok(offer)
}

fn static_string_of(
    env: &mut Env<'_>,
    class: &JNIStr,
    field: &JNIStr,
) -> jni::errors::Result<String> {
    let value = (env.get_static_field(class, field, jni_sig!("Ljava/lang/String;")))
        .and_then(JValueOwned::l)?;
    env.cast_local::<JString>(value)?.try_to_string(env)
}

fn mime_type_at(
    env: &mut Env<'_>,
    description: &JObject<'_>,
    index: jint,
) -> jni::errors::Result<String> {
    env.with_local_frame(REFERENCES_PER_MIME_TYPE, |env| {
        let mime_type = (env.call_method(
            description,
            jni_str!("getMimeType"),
            jni_sig!("(I)Ljava/lang/String;"),
            &[JValue::Int(index)],
        ))
        .and_then(JValueOwned::l)?;
        env.cast_local::<JString>(mime_type)?.try_to_string(env)
    })
}

fn first_item<'local>(
    env: &mut Env<'local>,
    clip: &JObject<'_>,
) -> jni::errors::Result<Option<JObject<'local>>> {
    if int_of(env, clip, jni_str!("getItemCount"))? <= FIRST_ITEM {
        return Ok(None);
    }
    (env.call_method(
        clip,
        jni_str!("getItemAt"),
        jni_sig!("(I)Landroid/content/ClipData$Item;"),
        &[JValue::Int(FIRST_ITEM)],
    ))
    .and_then(JValueOwned::l)
    .map(Some)
}

pub(crate) fn read_clip_text(
    env: &mut Env<'_>,
    context: &JObject<'_>,
    clip: &JObject<'_>,
) -> jni::errors::Result<ClipText> {
    let Some(item) = first_item(env, clip)? else {
        return Ok(ClipText::Empty);
    };
    let text = (env.call_method(
        &item,
        jni_str!("coerceToText"),
        jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
        &[JValue::Object(context)],
    ))
    .and_then(JValueOwned::l)?;
    if text.is_null() {
        return Ok(ClipText::Empty);
    }
    let text = object_of(
        env,
        &text,
        jni_str!("toString"),
        jni_sig!("()Ljava/lang/String;"),
    )?;
    env.cast_local::<JString>(text)?
        .try_to_string(env)
        .map(ClipText::Text)
}

pub(crate) fn open_typed_asset(
    env: &mut Env<'_>,
    context: &JObject<'_>,
    clip: &JObject<'_>,
    mime_type: &str,
) -> jni::errors::Result<Option<Global<JObject<'static>>>> {
    let Some(item) = first_item(env, clip)? else {
        return Ok(None);
    };
    let uri = object_of(
        env,
        &item,
        jni_str!("getUri"),
        jni_sig!("()Landroid/net/Uri;"),
    )?;
    if uri.is_null() {
        return Ok(None);
    }
    let resolver = object_of(
        env,
        context,
        jni_str!("getContentResolver"),
        jni_sig!("()Landroid/content/ContentResolver;"),
    )?;
    let mime_type = env.new_string(mime_type)?;
    let asset = (env.call_method(
        &resolver,
        jni_str!("openTypedAssetFileDescriptor"),
        OPEN_TYPED_ASSET,
        &[
            JValue::Object(&uri),
            JValue::Object(&mime_type),
            JValue::Object(&JObject::null()),
        ],
    ))
    .and_then(JValueOwned::l)?;
    if asset.is_null() {
        return Ok(None);
    }
    env.new_global_ref(asset).map(Some)
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ClipFailure {
    #[error("cannot read the text of the clip")]
    ReadText(#[source] jni::errors::Error),
    #[error("cannot open the {0} stream of the clip, so the app receives no stream")]
    OpenStream(String, #[source] jni::errors::Error),
}
