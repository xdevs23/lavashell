// SPDX-License-Identifier: GPL-3.0-only
use super::{AccessibilityBindingError, call_void, offset_of, package_name_of, virtual_view_id_of};
use crate::host_jni::{VIEW, int_of, object_of, static_int_of};
use crate::ui_thread::{UiThread, UiThreadError};
use jni::objects::JObject;
use jni::refs::Global;
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{AccessibilityEventSink, AccessibleChange, AccessibleView};
use lavashell_error_chain::message_chain;
use std::sync::Arc;

const ACCESSIBILITY_EVENT: &JNIStr = jni_str!("android/view/accessibility/AccessibilityEvent");
const ACCESSIBILITY_MANAGER: &JNIStr = jni_str!("android/view/accessibility/AccessibilityManager");
const REFERENCES_PER_EVENT: usize = 7;

pub struct ViewAccessibilityEvents {
    ui_thread: UiThread,
    target: Arc<EventTarget>,
}

struct EventTarget {
    view: Global<JObject<'static>>,
    manager: Global<JObject<'static>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ViewAccessibilityEventsError {
    #[error("the view is null")]
    NullView,
    #[error("cannot check whether the object is a view")]
    ViewClass(#[source] jni::errors::Error),
    #[error("the object is not a view")]
    NotAView,
    #[error("cannot read the accessibility manager of the view")]
    ReadAccessibilityManager(#[source] jni::errors::Error),
    #[error("the context of the view has no accessibility manager")]
    NoAccessibilityManager,
    #[error("cannot keep references to the view and its accessibility manager")]
    KeepReferences(#[source] jni::errors::Error),
}

#[derive(Debug, thiserror::Error)]
enum EventFailure {
    #[error("cannot post the accessibility events to the UI thread")]
    Post(#[source] UiThreadError),
    #[error("cannot read whether accessibility is enabled")]
    ReadEnabled(#[source] jni::errors::Error),
    #[error("cannot send the accessibility event {event_type} of the view {view:?}")]
    Change {
        event_type: &'static JNIStr,
        view: AccessibleView,
        #[source]
        failure: ChangeFailure,
    },
}

#[derive(Debug, thiserror::Error)]
enum ChangeFailure {
    #[error(transparent)]
    Convert(AccessibilityBindingError),
    #[error("cannot reserve local references for the accessibility event")]
    ReserveReferences(#[source] jni::errors::Error),
    #[error("cannot read the parent of the view")]
    ReadParent(#[source] jni::errors::Error),
    #[error("cannot build the accessibility event")]
    Build(#[source] jni::errors::Error),
    #[error("the parent of the view failed to send the accessibility event")]
    Send(#[source] jni::errors::Error),
}

impl ChangeFailure {
    fn with_caught_exception(self, env: &Env<'_>) -> Self {
        let caught = |failure| env.exception_catch().err().unwrap_or(failure);
        match self {
            convert @ Self::Convert(_) => convert,
            Self::ReserveReferences(failure) => Self::ReserveReferences(caught(failure)),
            Self::ReadParent(failure) => Self::ReadParent(caught(failure)),
            Self::Build(failure) => Self::Build(caught(failure)),
            Self::Send(failure) => Self::Send(caught(failure)),
        }
    }
}

enum AccessibilityState {
    Enabled,
    Disabled,
}

struct EventArguments<'change> {
    event_type: &'static JNIStr,
    source: AccessibleView,
    detail: EventDetail<'change>,
}

enum EventDetail<'change> {
    Plain,
    SubtreeChanged,
    TextEdited {
        from: jint,
        removed: jint,
        added: jint,
        before: &'change str,
        text: &'change str,
    },
    SelectionMoved {
        from: jint,
        to: jint,
        text: &'change str,
    },
}

impl ViewAccessibilityEvents {
    pub fn new(
        env: &mut Env<'_>,
        view: &JObject<'_>,
        ui_thread: UiThread,
    ) -> Result<Self, ViewAccessibilityEventsError> {
        if view.as_raw().is_null() {
            return Err(ViewAccessibilityEventsError::NullView);
        }
        if !(env.is_instance_of(view, VIEW)).map_err(ViewAccessibilityEventsError::ViewClass)? {
            return Err(ViewAccessibilityEventsError::NotAView);
        }
        let manager = (accessibility_manager_of(env, view))
            .map_err(ViewAccessibilityEventsError::ReadAccessibilityManager)?
            .ok_or(ViewAccessibilityEventsError::NoAccessibilityManager)?;
        let keep = |object: &JObject<'_>| {
            (env.new_global_ref(object)).map_err(ViewAccessibilityEventsError::KeepReferences)
        };
        let target = EventTarget {
            view: keep(view)?,
            manager: keep(&manager)?,
        };
        Ok(Self {
            ui_thread,
            target: Arc::new(target),
        })
    }
}

impl AccessibilityEventSink for ViewAccessibilityEvents {
    fn send(&self, changes: Vec<AccessibleChange>) {
        let target = Arc::clone(&self.target);
        let posted = self
            .ui_thread
            .post(move |env| target.send_changes(env, changes));
        if let Err(failure) = posted {
            log::warn!("{}", message_chain(EventFailure::Post(failure)));
        }
    }
}

impl EventTarget {
    fn send_changes(&self, env: &mut Env<'_>, changes: Vec<AccessibleChange>) {
        match self.accessibility_state(env) {
            Ok(AccessibilityState::Enabled) => {}
            Ok(AccessibilityState::Disabled) => {
                log::debug!(
                    "accessibility turned off before the view sent its accessibility events"
                );
                return;
            }
            Err(failure) => {
                let caught = env.exception_catch().err().unwrap_or(failure);
                log::warn!("{}", message_chain(EventFailure::ReadEnabled(caught)));
                return;
            }
        }
        for change in changes {
            let sent = (env.with_local_frame(REFERENCES_PER_EVENT, |env| {
                Ok(send_change(env, self.view.as_obj(), &change))
            }))
            .map_err(ChangeFailure::ReserveReferences)
            .flatten();
            if let Err(failure) = sent {
                let (event_type, view) = event_type_of(&change);
                let failure = EventFailure::Change {
                    event_type,
                    view,
                    failure: failure.with_caught_exception(env),
                };
                log::warn!("{}", message_chain(failure));
            }
        }
    }

    fn accessibility_state(&self, env: &mut Env<'_>) -> jni::errors::Result<AccessibilityState> {
        let enabled = (env.call_method(
            self.manager.as_obj(),
            jni_str!("isEnabled"),
            jni_sig!("()Z"),
            &[],
        ))
        .and_then(JValueOwned::z)?;
        Ok(if enabled {
            AccessibilityState::Enabled
        } else {
            AccessibilityState::Disabled
        })
    }
}

fn accessibility_manager_of<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
) -> jni::errors::Result<Option<JObject<'local>>> {
    let context = object_of(
        env,
        view,
        jni_str!("getContext"),
        jni_sig!("()Landroid/content/Context;"),
    )?;
    let manager_class = env.find_class(ACCESSIBILITY_MANAGER)?;
    let manager = (env.call_method(
        &context,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/Class;)Ljava/lang/Object;"),
        &[JValue::Object(&manager_class)],
    ))
    .and_then(JValueOwned::l)?;
    Ok((!manager.as_raw().is_null()).then_some(manager))
}

fn send_change(
    env: &mut Env<'_>,
    view: &JObject<'_>,
    change: &AccessibleChange,
) -> Result<(), ChangeFailure> {
    let arguments = event_arguments(change).map_err(ChangeFailure::Convert)?;
    let parent = object_of(
        env,
        view,
        jni_str!("getParent"),
        jni_sig!("()Landroid/view/ViewParent;"),
    )
    .map_err(ChangeFailure::ReadParent)?;
    if parent.as_raw().is_null() {
        log::debug!("the view left its window, so it sends no accessibility event");
        return Ok(());
    }
    let event = new_event(env, view, &arguments).map_err(ChangeFailure::Build)?;
    let sent = (env.call_method(
        &parent,
        jni_str!("requestSendAccessibilityEvent"),
        jni_sig!("(Landroid/view/View;Landroid/view/accessibility/AccessibilityEvent;)Z"),
        &[JValue::Object(view), JValue::Object(&event)],
    ))
    .and_then(JValueOwned::z)
    .map_err(ChangeFailure::Send)?;
    if !sent {
        log::debug!("the parent of the view dropped an accessibility event");
    }
    Ok(())
}

fn event_arguments(
    change: &AccessibleChange,
) -> Result<EventArguments<'_>, AccessibilityBindingError> {
    let (event_type, source) = event_type_of(change);
    let detail = match change {
        AccessibleChange::ContentChanged(_) => EventDetail::SubtreeChanged,
        AccessibleChange::TextChanged {
            before,
            text,
            utf16_start,
            utf16_removed,
            utf16_added,
            ..
        } => EventDetail::TextEdited {
            from: offset_of(*utf16_start)?,
            removed: offset_of(*utf16_removed)?,
            added: offset_of(*utf16_added)?,
            before,
            text,
        },
        AccessibleChange::SelectionChanged {
            text,
            utf16_selection,
            ..
        } => EventDetail::SelectionMoved {
            from: offset_of(utf16_selection.start)?,
            to: offset_of(utf16_selection.end)?,
            text,
        },
        AccessibleChange::Focused(_)
        | AccessibleChange::AccessibilityFocused(_)
        | AccessibleChange::AccessibilityFocusCleared(_)
        | AccessibleChange::HoverEntered(_)
        | AccessibleChange::HoverExited(_) => EventDetail::Plain,
    };
    Ok(EventArguments {
        event_type,
        source,
        detail,
    })
}

fn new_event<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
    arguments: &EventArguments<'_>,
) -> jni::errors::Result<JObject<'local>> {
    let event_type = static_int_of(env, ACCESSIBILITY_EVENT, arguments.event_type)?;
    let event = env.new_object(
        ACCESSIBILITY_EVENT,
        jni_sig!("(I)V"),
        &[JValue::Int(event_type)],
    )?;
    let source = virtual_view_id_of(env, arguments.source)?;
    call_void(
        env,
        &event,
        jni_str!("setSource"),
        jni_sig!("(Landroid/view/View;I)V"),
        &[JValue::Object(view), JValue::Int(source)],
    )?;
    let package = package_name_of(env, view)?;
    set_text(env, &event, jni_str!("setPackageName"), &package)?;
    match arguments.detail {
        EventDetail::Plain => {}
        EventDetail::SubtreeChanged => {
            let subtree = static_int_of(
                env,
                ACCESSIBILITY_EVENT,
                jni_str!("CONTENT_CHANGE_TYPE_SUBTREE"),
            )?;
            set_int(env, &event, jni_str!("setContentChangeTypes"), subtree)?;
        }
        EventDetail::TextEdited {
            from,
            removed,
            added,
            before,
            text,
        } => {
            set_int(env, &event, jni_str!("setFromIndex"), from)?;
            set_int(env, &event, jni_str!("setRemovedCount"), removed)?;
            set_int(env, &event, jni_str!("setAddedCount"), added)?;
            let before = env.new_string(before)?;
            set_text(env, &event, jni_str!("setBeforeText"), &before)?;
            let text = env.new_string(text)?;
            add_text(env, &event, &text)?;
        }
        EventDetail::SelectionMoved { from, to, text } => {
            set_int(env, &event, jni_str!("setFromIndex"), from)?;
            set_int(env, &event, jni_str!("setToIndex"), to)?;
            let text = env.new_string(text)?;
            let length = int_of(env, &text, jni_str!("length"))?;
            add_text(env, &event, &text)?;
            set_int(env, &event, jni_str!("setItemCount"), length)?;
        }
    }
    Ok(event)
}

fn event_type_of(change: &AccessibleChange) -> (&'static JNIStr, AccessibleView) {
    match change {
        AccessibleChange::ContentChanged(view) => (jni_str!("TYPE_WINDOW_CONTENT_CHANGED"), *view),
        AccessibleChange::Focused(view) => (jni_str!("TYPE_VIEW_FOCUSED"), *view),
        AccessibleChange::AccessibilityFocused(view) => {
            (jni_str!("TYPE_VIEW_ACCESSIBILITY_FOCUSED"), *view)
        }
        AccessibleChange::AccessibilityFocusCleared(view) => {
            (jni_str!("TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED"), *view)
        }
        AccessibleChange::TextChanged { view, .. } => (jni_str!("TYPE_VIEW_TEXT_CHANGED"), *view),
        AccessibleChange::SelectionChanged { view, .. } => {
            (jni_str!("TYPE_VIEW_TEXT_SELECTION_CHANGED"), *view)
        }
        AccessibleChange::HoverEntered(view) => (jni_str!("TYPE_VIEW_HOVER_ENTER"), *view),
        AccessibleChange::HoverExited(view) => (jni_str!("TYPE_VIEW_HOVER_EXIT"), *view),
    }
}

fn add_text(env: &mut Env<'_>, event: &JObject<'_>, text: &JObject<'_>) -> jni::errors::Result<()> {
    let texts = object_of(
        env,
        event,
        jni_str!("getText"),
        jni_sig!("()Ljava/util/List;"),
    )?;
    let added = (env.call_method(
        &texts,
        jni_str!("add"),
        jni_sig!("(Ljava/lang/Object;)Z"),
        &[JValue::Object(text)],
    ))
    .and_then(JValueOwned::z)?;
    if !added {
        log::debug!("the accessibility event kept its earlier text");
    }
    Ok(())
}

fn set_int(
    env: &mut Env<'_>,
    event: &JObject<'_>,
    method: &JNIStr,
    value: jint,
) -> jni::errors::Result<()> {
    call_void(env, event, method, jni_sig!("(I)V"), &[JValue::Int(value)])
}

fn set_text(
    env: &mut Env<'_>,
    event: &JObject<'_>,
    method: &JNIStr,
    text: &JObject<'_>,
) -> jni::errors::Result<()> {
    call_void(
        env,
        event,
        method,
        jni_sig!("(Ljava/lang/CharSequence;)V"),
        &[JValue::Object(text)],
    )
}
