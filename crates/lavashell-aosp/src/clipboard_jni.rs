// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use crate::JavaObjectError;
use crate::clip_jni::{ClipFailure, clip_offer_of, open_typed_asset, read_clip_text};
use crate::clip_stream_jni::StreamCopies;
use crate::host_jni::object_of;
use crate::java_object_error::{CONTEXT, ensure_context};
use jni::objects::JObject;
use jni::refs::Global;
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::{Env, JValue, JValueOwned, JavaVM, jni_sig, jni_str};
use lavashell_aosp_host::{ClipOffer, ClipReader, ClipSet, ClipText, ClipboardAccess, StreamCopy};
use lavashell_error_chain::message_chain;
use std::os::fd::OwnedFd;

const CLIP_DATA: &JNIStr = jni_str!("android/content/ClipData");
const NEW_PLAIN_TEXT: MethodSignature<'static, 'static> =
    jni_sig!("(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;");

pub struct SystemClipboard {
    vm: JavaVM,
    context: Global<JObject<'static>>,
    manager: Global<JObject<'static>>,
    copies: StreamCopies,
}

impl SystemClipboard {
    pub fn new(env: &mut Env<'_>, context: &JObject<'_>) -> Result<Self, JavaObjectError> {
        ensure_context(env, context)?;
        (read_clipboard(env, context))
            .map_err(JavaObjectError::ReadClipboardService)?
            .ok_or(JavaObjectError::NoClipboardService)
    }

    fn primary_clip<'local>(&self, env: &mut Env<'local>) -> jni::errors::Result<JObject<'local>> {
        object_of(
            env,
            self.manager.as_obj(),
            jni_str!("getPrimaryClip"),
            jni_sig!("()Landroid/content/ClipData;"),
        )
    }

    fn read_text_of_primary_clip(&self, env: &mut Env<'_>) -> jni::errors::Result<ClipText> {
        let clip = self.primary_clip(env)?;
        if clip.as_raw().is_null() {
            return Ok(ClipText::Empty);
        }
        read_clip_text(env, self.context.as_obj(), &clip)
    }

    fn open_primary_stream(
        &self,
        env: &mut Env<'_>,
        mime_type: &str,
    ) -> jni::errors::Result<Option<Global<JObject<'static>>>> {
        let clip = self.primary_clip(env)?;
        if clip.as_raw().is_null() {
            return Ok(None);
        }
        open_typed_asset(env, self.context.as_obj(), &clip, mime_type)
    }

    fn read_primary_offer(&self, env: &mut Env<'_>) -> jni::errors::Result<Option<ClipOffer>> {
        let description = object_of(
            env,
            self.manager.as_obj(),
            jni_str!("getPrimaryClipDescription"),
            jni_sig!("()Landroid/content/ClipDescription;"),
        )?;
        if description.as_raw().is_null() {
            return Ok(None);
        }
        clip_offer_of(env, &description).map(Some)
    }

    fn set_primary_text(&self, env: &mut Env<'_>, text: &str) -> jni::errors::Result<()> {
        let text = env.new_string(text)?;
        let clip = (env.call_static_method(
            CLIP_DATA,
            jni_str!("newPlainText"),
            NEW_PLAIN_TEXT,
            &[JValue::Object(&JObject::null()), JValue::Object(&text)],
        ))
        .and_then(JValueOwned::l)?;
        (env.call_method(
            self.manager.as_obj(),
            jni_str!("setPrimaryClip"),
            jni_sig!("(Landroid/content/ClipData;)V"),
            &[JValue::Object(&clip)],
        ))
        .and_then(JValueOwned::v)
    }
}

fn read_clipboard(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> jni::errors::Result<Option<SystemClipboard>> {
    let service = (env.get_static_field(
        CONTEXT,
        jni_str!("CLIPBOARD_SERVICE"),
        jni_sig!("Ljava/lang/String;"),
    ))
    .and_then(JValueOwned::l)?;
    let manager = (env.call_method(
        context,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
        &[JValue::Object(&service)],
    ))
    .and_then(JValueOwned::l)?;
    if manager.as_raw().is_null() {
        return Ok(None);
    }
    let vm = env.get_java_vm()?;
    Ok(Some(SystemClipboard {
        context: env.new_global_ref(context)?,
        manager: env.new_global_ref(manager)?,
        copies: StreamCopies::new(vm.clone()),
        vm,
    }))
}

impl ClipReader for SystemClipboard {
    fn read_text(&self) -> ClipText {
        let read = (self.vm).attach_current_thread(|env| self.read_text_of_primary_clip(env));
        read.unwrap_or_else(|failure| {
            log::warn!(
                "{}, so the app finds the clipboard empty",
                message_chain(ClipFailure::ReadText(failure))
            );
            ClipText::Unreadable
        })
    }

    fn copy_stream(&self, mime_type: &str, into: OwnedFd) -> StreamCopy {
        let opened =
            (self.vm).attach_current_thread(|env| self.open_primary_stream(env, mime_type));
        match opened {
            Ok(Some(asset)) => self.copies.start(asset, into),
            Ok(None) => StreamCopy::NoStream,
            Err(failure) => {
                let failure = ClipFailure::OpenStream(mime_type.to_owned(), failure);
                log::warn!("{}", message_chain(failure));
                StreamCopy::NoStream
            }
        }
    }
}

impl ClipboardAccess for SystemClipboard {
    fn read_offer(&self) -> Option<ClipOffer> {
        let read = (self.vm).attach_current_thread(|env| self.read_primary_offer(env));
        read.unwrap_or_else(|failure| {
            log::warn!(
                "{}, so the app finds the clipboard empty",
                message_chain(ClipboardFailure::ReadOffer(failure))
            );
            None
        })
    }

    fn set_text(&self, text: &str) -> ClipSet {
        match (self.vm).attach_current_thread(|env| self.set_primary_text(env, text)) {
            Ok(()) => ClipSet::Set,
            Err(failure) => {
                log::warn!("{}", message_chain(ClipboardFailure::SetText(failure)));
                ClipSet::Refused
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum ClipboardFailure {
    #[error("cannot read the formats of the clipboard")]
    ReadOffer(#[source] jni::errors::Error),
    #[error("cannot set the text of the clipboard")]
    SetText(#[source] jni::errors::Error),
}
