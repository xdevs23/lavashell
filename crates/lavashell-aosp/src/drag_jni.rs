// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod view_drags;

use crate::clip_jni::{ClipContentReader, clip_offer_of};
use crate::host_jni::{bool_of, float_of, int_of, object_of, static_int_of};
use jni::objects::JObject;
use jni::refs::Global;
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, JavaVM, jni_sig, jni_str};
use lavashell_aosp_host::{ClipOffer, ClipReader, ClipText, DragInput, PixelPosition, StreamCopy};
use lavashell_core::units::Px;
use lavashell_error_chain::message_chain;
use std::os::fd::OwnedFd;

pub use view_drags::{ViewDrags, ViewDragsError};

const DRAG_EVENT: &JNIStr = jni_str!("android/view/DragEvent");
const ACTIVITY: &JNIStr = jni_str!("android/app/Activity");

#[derive(Clone, Copy)]
enum DragEventAction {
    Started,
    Entered,
    Location,
    Exited,
    Drop,
    Ended,
}

const DRAG_EVENT_ACTIONS: [(&JNIStr, DragEventAction); 6] = [
    (jni_str!("ACTION_DRAG_STARTED"), DragEventAction::Started),
    (jni_str!("ACTION_DRAG_ENTERED"), DragEventAction::Entered),
    (jni_str!("ACTION_DRAG_LOCATION"), DragEventAction::Location),
    (jni_str!("ACTION_DRAG_EXITED"), DragEventAction::Exited),
    (jni_str!("ACTION_DROP"), DragEventAction::Drop),
    (jni_str!("ACTION_DRAG_ENDED"), DragEventAction::Ended),
];

#[derive(Debug, thiserror::Error)]
pub enum DragEventError {
    #[error("an exception is pending, so JNI cannot convert the drag event")]
    PendingException,
    #[error("the drag event is null")]
    NullDragEvent,
    #[error("cannot check whether the object is a drag event")]
    DragEventClass(#[source] jni::errors::Error),
    #[error("the object is not a drag event")]
    NotADragEvent,
    #[error("the activity of the drag event is null")]
    NullActivity,
    #[error("cannot check whether the object is an activity")]
    ActivityClass(#[source] jni::errors::Error),
    #[error("the object is not an activity")]
    NotAnActivity,
    #[error("cannot read the action of the drag event")]
    ReadAction(#[source] jni::errors::Error),
    #[error("the drag event has the action {0}, which is not an action of a drag")]
    UnknownAction(jint),
    #[error("cannot read the formats that the drag offers")]
    ReadOffer(#[source] jni::errors::Error),
    #[error("the started drag carries no description of the clip it offers")]
    NoClipDescription,
    #[error("cannot read the position of the drag event")]
    ReadPosition(#[source] jni::errors::Error),
    #[error("cannot read the dropped clip")]
    ReadDroppedClip(#[source] jni::errors::Error),
    #[error("the drop carries no clip")]
    NoDroppedClip,
    #[error("cannot request the permissions to read the dropped clip")]
    RequestPermissions(#[source] jni::errors::Error),
    #[error("cannot read whether the drag ended with a drop")]
    ReadResult(#[source] jni::errors::Error),
}

#[derive(Debug, thiserror::Error)]
#[error("cannot release the permissions to read a dropped clip")]
struct ReleasePermissionsFailure(#[source] jni::errors::Error);

pub fn drag_input_of(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    event: &JObject<'_>,
) -> Result<DragInput, DragEventError> {
    ensure_drag_event(env, activity, event)?;
    Ok(match action_of(env, event)? {
        DragEventAction::Started => DragInput::Started(offer_of(env, event)?),
        DragEventAction::Entered => DragInput::Entered,
        DragEventAction::Location => DragInput::Location(position_of(env, event)?),
        DragEventAction::Exited => DragInput::Exited,
        DragEventAction::Drop => {
            let position = position_of(env, event)?;
            DragInput::Dropped(position, Box::new(DroppedClip::of(env, activity, event)?))
        }
        DragEventAction::Ended => {
            let dropped =
                bool_of(env, event, jni_str!("getResult")).map_err(DragEventError::ReadResult)?;
            DragInput::Ended { dropped }
        }
    })
}

fn ensure_drag_event(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    event: &JObject<'_>,
) -> Result<(), DragEventError> {
    if env.exception_check() {
        return Err(DragEventError::PendingException);
    }
    if event.as_raw().is_null() {
        return Err(DragEventError::NullDragEvent);
    }
    if !(env.is_instance_of(event, DRAG_EVENT)).map_err(DragEventError::DragEventClass)? {
        return Err(DragEventError::NotADragEvent);
    }
    if activity.as_raw().is_null() {
        return Err(DragEventError::NullActivity);
    }
    if !(env.is_instance_of(activity, ACTIVITY)).map_err(DragEventError::ActivityClass)? {
        return Err(DragEventError::NotAnActivity);
    }
    Ok(())
}

fn action_of(env: &mut Env<'_>, event: &JObject<'_>) -> Result<DragEventAction, DragEventError> {
    let code = int_of(env, event, jni_str!("getAction")).map_err(DragEventError::ReadAction)?;
    for (field, action) in DRAG_EVENT_ACTIONS {
        if static_int_of(env, DRAG_EVENT, field).map_err(DragEventError::ReadAction)? == code {
            return Ok(action);
        }
    }
    Err(DragEventError::UnknownAction(code))
}

fn offer_of(env: &mut Env<'_>, event: &JObject<'_>) -> Result<ClipOffer, DragEventError> {
    let description = object_of(
        env,
        event,
        jni_str!("getClipDescription"),
        jni_sig!("()Landroid/content/ClipDescription;"),
    )
    .map_err(DragEventError::ReadOffer)?;
    if description.as_raw().is_null() {
        return Err(DragEventError::NoClipDescription);
    }
    clip_offer_of(env, &description).map_err(DragEventError::ReadOffer)
}

fn position_of(env: &mut Env<'_>, event: &JObject<'_>) -> Result<PixelPosition, DragEventError> {
    let x = float_of(env, event, jni_str!("getX")).map_err(DragEventError::ReadPosition)?;
    let y = float_of(env, event, jni_str!("getY")).map_err(DragEventError::ReadPosition)?;
    Ok(PixelPosition {
        x: Px::new(f64::from(x)),
        y: Px::new(f64::from(y)),
    })
}

struct DroppedClip {
    contents: ClipContentReader,
    granted: GrantedClip,
}

struct GrantedClip {
    vm: JavaVM,
    clip: Global<JObject<'static>>,
    permissions: Option<Global<JObject<'static>>>,
}

impl DroppedClip {
    fn of(
        env: &mut Env<'_>,
        activity: &JObject<'_>,
        event: &JObject<'_>,
    ) -> Result<Self, DragEventError> {
        let clip = object_of(
            env,
            event,
            jni_str!("getClipData"),
            jni_sig!("()Landroid/content/ClipData;"),
        )
        .map_err(DragEventError::ReadDroppedClip)?;
        if clip.as_raw().is_null() {
            return Err(DragEventError::NoDroppedClip);
        }
        let clip = env
            .new_global_ref(clip)
            .map_err(DragEventError::ReadDroppedClip)?;
        let vm = env.get_java_vm().map_err(DragEventError::ReadDroppedClip)?;
        let granted = GrantedClip {
            vm: vm.clone(),
            clip,
            permissions: request_permissions(env, activity, event)?,
        };
        let context = env
            .new_global_ref(activity)
            .map_err(DragEventError::ReadDroppedClip)?;
        Ok(Self {
            contents: ClipContentReader::new(vm, context),
            granted,
        })
    }

    fn local_clip<'local>(&self, env: &mut Env<'local>) -> jni::errors::Result<JObject<'local>> {
        env.new_local_ref(self.granted.clip.as_obj())
    }
}

fn request_permissions(
    env: &mut Env<'_>,
    activity: &JObject<'_>,
    event: &JObject<'_>,
) -> Result<Option<Global<JObject<'static>>>, DragEventError> {
    let granted = (env.call_method(
        activity,
        jni_str!("requestDragAndDropPermissions"),
        jni_sig!("(Landroid/view/DragEvent;)Landroid/view/DragAndDropPermissions;"),
        &[JValue::Object(event)],
    ))
    .and_then(JValueOwned::l)
    .map_err(DragEventError::RequestPermissions)?;
    if granted.as_raw().is_null() {
        return Ok(None);
    }
    (env.new_global_ref(granted))
        .map(Some)
        .map_err(DragEventError::RequestPermissions)
}

impl ClipReader for DroppedClip {
    fn read_text(&self) -> ClipText {
        self.contents.read_text(|env| self.local_clip(env))
    }

    fn copy_stream(&self, mime_type: &str, into: OwnedFd) -> StreamCopy {
        (self.contents).copy_stream(|env| self.local_clip(env), mime_type, into)
    }
}

impl Drop for GrantedClip {
    fn drop(&mut self) {
        let Some(permissions) = &self.permissions else {
            return;
        };
        let released = self.vm.attach_current_thread(|env| {
            (env.call_method(
                permissions.as_obj(),
                jni_str!("release"),
                jni_sig!("()V"),
                &[],
            ))
            .and_then(JValueOwned::v)
            .or_else(|failure| {
                env.exception_catch()?;
                Err(failure)
            })
        });
        if let Err(failure) = released {
            log::warn!("{}", message_chain(ReleasePermissionsFailure(failure)));
        }
    }
}
