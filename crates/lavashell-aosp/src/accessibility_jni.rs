// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
mod node_info;
mod view_accessibility_events;

use crate::host_jni::{int_of, object_of, static_int_of};
use jni::objects::{JObject, JString};
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{AccessibleAction, AccessibleActionKind, AccessibleView, FocusKind};
use std::num::TryFromIntError;

pub use node_info::new_accessibility_node_info;
pub use view_accessibility_events::{ViewAccessibilityEvents, ViewAccessibilityEventsError};

const NODE_PROVIDER: &JNIStr = jni_str!("android/view/accessibility/AccessibilityNodeProvider");
const NODE_INFO: &JNIStr = jni_str!("android/view/accessibility/AccessibilityNodeInfo");
const NODE_ACTION: &JNIStr =
    jni_str!("android/view/accessibility/AccessibilityNodeInfo$AccessibilityAction");

#[derive(Debug, thiserror::Error)]
pub enum AccessibilityBindingError {
    #[error("cannot read the constants for accessible views, actions and focus kinds")]
    ReadConstants(#[source] jni::errors::Error),
    #[error("cannot read the arguments of an accessibility action")]
    ReadArguments(#[source] jni::errors::Error),
    #[error("the view that hosts the accessible nodes is null")]
    NullView,
    #[error("cannot build the accessibility node info of a view")]
    BuildNodeInfo(#[source] jni::errors::Error),
    #[error(
        "the window coordinate {0} is outside the screen coordinates that a node info supports"
    )]
    CoordinateOutOfRange(f64),
    #[error(
        "the window coordinate {coordinate} moved by the screen location {offset} of the view leaves the screen coordinates"
    )]
    ScreenCoordinateOutOfRange { coordinate: jint, offset: jint },
    #[error("the range value {0} is outside the values that a node info supports")]
    RangeValueOutOfRange(f64),
    #[error("the UTF-16 offset {offset} is larger than the largest offset a node info supports")]
    OffsetTooLarge {
        offset: u32,
        #[source]
        failure: TryFromIntError,
    },
}

pub fn accessible_view_of(
    env: &mut Env<'_>,
    virtual_view_id: jint,
) -> Result<AccessibleView, AccessibilityBindingError> {
    let host = host_view_id(env).map_err(AccessibilityBindingError::ReadConstants)?;
    Ok(if virtual_view_id == host {
        AccessibleView::Host
    } else {
        AccessibleView::Virtual(virtual_view_id)
    })
}

pub fn focus_kind_of(
    env: &mut Env<'_>,
    focus: jint,
) -> Result<Option<FocusKind>, AccessibilityBindingError> {
    for kind in FocusKind::ALL {
        let field = match kind {
            FocusKind::Input => jni_str!("FOCUS_INPUT"),
            FocusKind::Accessibility => jni_str!("FOCUS_ACCESSIBILITY"),
        };
        let constant = static_int_of(env, NODE_INFO, field)
            .map_err(AccessibilityBindingError::ReadConstants)?;
        if constant == focus {
            return Ok(Some(kind));
        }
    }
    Ok(None)
}

pub fn accessible_action_of(
    env: &mut Env<'_>,
    action: jint,
    arguments: &JObject<'_>,
) -> Result<Option<AccessibleAction>, AccessibilityBindingError> {
    for kind in AccessibleActionKind::ALL {
        let id = action_id_of(env, kind).map_err(AccessibilityBindingError::ReadConstants)?;
        if id == action {
            return (action_with_arguments(env, kind, arguments))
                .map_err(AccessibilityBindingError::ReadArguments);
        }
    }
    Ok(None)
}

pub(crate) fn virtual_view_id_of(
    env: &mut Env<'_>,
    view: AccessibleView,
) -> jni::errors::Result<jint> {
    match view {
        AccessibleView::Host => host_view_id(env),
        AccessibleView::Virtual(id) => Ok(id),
    }
}

pub(crate) fn node_action_of<'local>(
    env: &mut Env<'local>,
    kind: AccessibleActionKind,
) -> jni::errors::Result<JObject<'local>> {
    (env.get_static_field(
        NODE_ACTION,
        node_action_field(kind),
        jni_sig!("Landroid/view/accessibility/AccessibilityNodeInfo$AccessibilityAction;"),
    ))
    .and_then(JValueOwned::l)
}

fn call_void(
    env: &mut Env<'_>,
    target: &JObject<'_>,
    method: &JNIStr,
    signature: MethodSignature<'_, '_>,
    arguments: &[JValue<'_>],
) -> jni::errors::Result<()> {
    (env.call_method(target, method, signature, arguments)).and_then(JValueOwned::v)
}

fn package_name_of<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
) -> jni::errors::Result<JObject<'local>> {
    let context = object_of(
        env,
        view,
        jni_str!("getContext"),
        jni_sig!("()Landroid/content/Context;"),
    )?;
    object_of(
        env,
        &context,
        jni_str!("getPackageName"),
        jni_sig!("()Ljava/lang/String;"),
    )
}

fn host_view_id(env: &mut Env<'_>) -> jni::errors::Result<jint> {
    static_int_of(env, NODE_PROVIDER, jni_str!("HOST_VIEW_ID"))
}

fn action_id_of(env: &mut Env<'_>, kind: AccessibleActionKind) -> jni::errors::Result<jint> {
    let action = node_action_of(env, kind)?;
    int_of(env, &action, jni_str!("getId"))
}

fn node_action_field(kind: AccessibleActionKind) -> &'static JNIStr {
    match kind {
        AccessibleActionKind::Click => jni_str!("ACTION_CLICK"),
        AccessibleActionKind::LongClick => jni_str!("ACTION_LONG_CLICK"),
        AccessibleActionKind::Focus => jni_str!("ACTION_FOCUS"),
        AccessibleActionKind::ClearFocus => jni_str!("ACTION_CLEAR_FOCUS"),
        AccessibleActionKind::AccessibilityFocus => jni_str!("ACTION_ACCESSIBILITY_FOCUS"),
        AccessibleActionKind::ClearAccessibilityFocus => {
            jni_str!("ACTION_CLEAR_ACCESSIBILITY_FOCUS")
        }
        AccessibleActionKind::ScrollForward => jni_str!("ACTION_SCROLL_FORWARD"),
        AccessibleActionKind::ScrollBackward => jni_str!("ACTION_SCROLL_BACKWARD"),
        AccessibleActionKind::Expand => jni_str!("ACTION_EXPAND"),
        AccessibleActionKind::Collapse => jni_str!("ACTION_COLLAPSE"),
        AccessibleActionKind::SetText => jni_str!("ACTION_SET_TEXT"),
        AccessibleActionKind::SetSelection => jni_str!("ACTION_SET_SELECTION"),
        AccessibleActionKind::ShowOnScreen => jni_str!("ACTION_SHOW_ON_SCREEN"),
        AccessibleActionKind::SetProgress => jni_str!("ACTION_SET_PROGRESS"),
    }
}

fn action_with_arguments(
    env: &mut Env<'_>,
    kind: AccessibleActionKind,
    arguments: &JObject<'_>,
) -> jni::errors::Result<Option<AccessibleAction>> {
    let arguments = ActionArguments(arguments);
    Ok(Some(match kind {
        AccessibleActionKind::Click => AccessibleAction::Click,
        AccessibleActionKind::LongClick => AccessibleAction::LongClick,
        AccessibleActionKind::Focus => AccessibleAction::Focus,
        AccessibleActionKind::ClearFocus => AccessibleAction::ClearFocus,
        AccessibleActionKind::AccessibilityFocus => AccessibleAction::AccessibilityFocus,
        AccessibleActionKind::ClearAccessibilityFocus => AccessibleAction::ClearAccessibilityFocus,
        AccessibleActionKind::ScrollForward => AccessibleAction::ScrollForward,
        AccessibleActionKind::ScrollBackward => AccessibleAction::ScrollBackward,
        AccessibleActionKind::Expand => AccessibleAction::Expand,
        AccessibleActionKind::Collapse => AccessibleAction::Collapse,
        AccessibleActionKind::ShowOnScreen => AccessibleAction::ShowOnScreen,
        AccessibleActionKind::SetText => AccessibleAction::SetText(
            (arguments.text(env, jni_str!("ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE")))?
                .unwrap_or_default(),
        ),
        AccessibleActionKind::SetSelection => {
            let start = arguments.offset(env, jni_str!("ACTION_ARGUMENT_SELECTION_START_INT"))?;
            let end = arguments.offset(env, jni_str!("ACTION_ARGUMENT_SELECTION_END_INT"))?;
            let (Some(start), Some(end)) = (start, end) else {
                return Ok(None);
            };
            AccessibleAction::SetSelection(start..end)
        }
        AccessibleActionKind::SetProgress => {
            let Some(progress) =
                arguments.progress(env, jni_str!("ACTION_ARGUMENT_PROGRESS_VALUE"))?
            else {
                return Ok(None);
            };
            AccessibleAction::SetProgress(progress)
        }
    }))
}

struct ActionArguments<'bundle, 'local>(&'bundle JObject<'local>);

impl ActionArguments<'_, '_> {
    fn key<'local>(
        &self,
        env: &mut Env<'local>,
        field: &JNIStr,
    ) -> jni::errors::Result<Option<JObject<'local>>> {
        if self.0.as_raw().is_null() {
            return Ok(None);
        }
        let key = (env.get_static_field(NODE_INFO, field, jni_sig!("Ljava/lang/String;")))
            .and_then(JValueOwned::l)?;
        let contained = (env.call_method(
            self.0,
            jni_str!("containsKey"),
            jni_sig!("(Ljava/lang/String;)Z"),
            &[JValue::Object(&key)],
        ))
        .and_then(JValueOwned::z)?;
        Ok(contained.then_some(key))
    }

    fn text(&self, env: &mut Env<'_>, field: &JNIStr) -> jni::errors::Result<Option<String>> {
        let Some(key) = self.key(env, field)? else {
            return Ok(None);
        };
        let text = (env.call_method(
            self.0,
            jni_str!("getCharSequence"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/CharSequence;"),
            &[JValue::Object(&key)],
        ))
        .and_then(JValueOwned::l)?;
        if text.as_raw().is_null() {
            return Ok(None);
        }
        let string = object_of(
            env,
            &text,
            jni_str!("toString"),
            jni_sig!("()Ljava/lang/String;"),
        )?;
        env.cast_local::<JString>(string)?
            .try_to_string(env)
            .map(Some)
    }

    fn offset(&self, env: &mut Env<'_>, field: &JNIStr) -> jni::errors::Result<Option<u32>> {
        let Some(key) = self.key(env, field)? else {
            return Ok(None);
        };
        let offset = (env.call_method(
            self.0,
            jni_str!("getInt"),
            jni_sig!("(Ljava/lang/String;)I"),
            &[JValue::Object(&key)],
        ))
        .and_then(JValueOwned::i)?;
        Ok(u32::try_from(offset).ok())
    }

    fn progress(&self, env: &mut Env<'_>, field: &JNIStr) -> jni::errors::Result<Option<f64>> {
        let Some(key) = self.key(env, field)? else {
            return Ok(None);
        };
        let progress = (env.call_method(
            self.0,
            jni_str!("getFloat"),
            jni_sig!("(Ljava/lang/String;)F"),
            &[JValue::Object(&key)],
        ))
        .and_then(JValueOwned::f)?;
        Ok(Some(f64::from(progress)))
    }
}

fn offset_of(offset: u32) -> Result<jint, AccessibilityBindingError> {
    jint::try_from(offset)
        .map_err(|failure| AccessibilityBindingError::OffsetTooLarge { offset, failure })
}
