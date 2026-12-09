// SPDX-License-Identifier: GPL-3.0-only
use crate::clip_jni::plain_text_clip;
use crate::host::HostScreen;
use crate::host_jni::{int_of, static_int_of};
use crate::ui_thread::{UiThread, UiThreadError};
use jni::objects::JObject;
use jni::refs::Global;
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{DragControl, DragStartId, DragStartOutcome};
use lavashell_error_chain::message_chain;
use std::sync::{Arc, Weak};

const VIEW: &JNIStr = jni_str!("android/view/View");
const DRAG_SHADOW_BUILDER: &JNIStr = jni_str!("android/view/View$DragShadowBuilder");

pub struct ViewDrags {
    ui_thread: UiThread,
    view: Arc<Global<JObject<'static>>>,
    screen: Weak<HostScreen>,
}

#[derive(Debug, thiserror::Error)]
pub enum ViewDragsError {
    #[error("the view is null")]
    NullView,
    #[error("cannot check whether the object is a view")]
    ViewClass(#[source] jni::errors::Error),
    #[error("the object is not a view")]
    NotAView,
    #[error("cannot keep a reference to the view")]
    KeepView(#[source] jni::errors::Error),
}

#[derive(Clone, Copy, Debug)]
enum ViewDragCall {
    StartDragAndDrop,
    CancelDragAndDrop,
}

#[derive(Debug, thiserror::Error)]
enum DragCallFailure {
    #[error("a call into the virtual machine failed")]
    Framework(#[from] jni::errors::Error),
    #[error("the view is {width} by {height} pixels, which leaves its drag shadow empty")]
    EmptyShadow { width: jint, height: jint },
    #[error("the system refused to start the drag")]
    Refused,
}

impl DragCallFailure {
    fn start_outcome(&self) -> DragStartOutcome {
        match self {
            Self::Framework(_) => DragStartOutcome::CallFailed,
            Self::EmptyShadow { .. } => DragStartOutcome::EmptyShadow,
            Self::Refused => DragStartOutcome::SystemRefused,
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum ViewDragFailure {
    #[error("cannot post the call {0:?} to the UI thread")]
    Post(ViewDragCall, #[source] UiThreadError),
    #[error("the call {0:?} on the view failed")]
    Call(ViewDragCall, #[source] DragCallFailure),
}

impl ViewDrags {
    pub fn new(
        env: &mut Env<'_>,
        view: &JObject<'_>,
        ui_thread: UiThread,
        screen: Weak<HostScreen>,
    ) -> Result<Self, ViewDragsError> {
        if view.as_raw().is_null() {
            return Err(ViewDragsError::NullView);
        }
        if !(env.is_instance_of(view, VIEW)).map_err(ViewDragsError::ViewClass)? {
            return Err(ViewDragsError::NotAView);
        }
        let view = env.new_global_ref(view).map_err(ViewDragsError::KeepView)?;
        Ok(Self {
            ui_thread,
            view: Arc::new(view),
            screen,
        })
    }

    fn post(
        &self,
        call: ViewDragCall,
        task: impl FnOnce(&mut Env<'_>, &JObject<'static>) + Send + 'static,
    ) {
        let view = Arc::clone(&self.view);
        if let Err(failure) = self.ui_thread.post(move |env| task(env, view.as_obj())) {
            log::warn!("{}", message_chain(ViewDragFailure::Post(call, failure)));
        }
    }
}

struct StartReport {
    screen: Weak<HostScreen>,
    id: DragStartId,
    outcome: Option<DragStartOutcome>,
}

impl StartReport {
    fn finish(mut self, outcome: DragStartOutcome) {
        self.outcome = Some(outcome);
    }
}

impl Drop for StartReport {
    fn drop(&mut self) {
        let outcome = self.outcome.unwrap_or_else(|| {
            log::debug!("the start of a drag never ran on the UI thread");
            DragStartOutcome::CallFailed
        });
        match self.screen.upgrade() {
            Some(screen) => screen.drag_started(self.id, outcome),
            None => log::debug!(
                "the screen of a drag closed before it learned whether the drag started"
            ),
        }
    }
}

impl DragControl for ViewDrags {
    fn start_drag(&self, id: DragStartId, text: String) {
        let report = StartReport {
            screen: Weak::clone(&self.screen),
            id,
            outcome: None,
        };
        self.post(ViewDragCall::StartDragAndDrop, move |env, view| {
            let outcome = match call_on_view(env, |env| start_drag_and_drop(env, view, &text)) {
                Ok(()) => DragStartOutcome::Started,
                Err(failure) => {
                    let outcome = failure.start_outcome();
                    let failure = ViewDragFailure::Call(ViewDragCall::StartDragAndDrop, failure);
                    log::warn!("{}", message_chain(failure));
                    outcome
                }
            };
            report.finish(outcome);
        });
    }

    fn cancel_drag(&self) {
        self.post(ViewDragCall::CancelDragAndDrop, |env, view| {
            if let Err(failure) = call_on_view(env, |env| cancel_drag_and_drop(env, view)) {
                let failure = ViewDragFailure::Call(ViewDragCall::CancelDragAndDrop, failure);
                log::warn!("{}", message_chain(failure));
            }
        });
    }
}

fn call_on_view<T>(
    env: &mut Env<'_>,
    call: impl FnOnce(&mut Env<'_>) -> Result<T, DragCallFailure>,
) -> Result<T, DragCallFailure> {
    call(env).map_err(|failure| match (failure, env.exception_catch()) {
        (DragCallFailure::Framework(_), Err(caught)) => DragCallFailure::Framework(caught),
        (failure, _) => failure,
    })
}

fn start_drag_and_drop(
    env: &mut Env<'_>,
    view: &JObject<'_>,
    text: &str,
) -> Result<(), DragCallFailure> {
    let width = int_of(env, view, jni_str!("getWidth"))?;
    let height = int_of(env, view, jni_str!("getHeight"))?;
    if width <= 0 || height <= 0 {
        return Err(DragCallFailure::EmptyShadow { width, height });
    }
    let clip = plain_text_clip(env, text)?;
    let shadow = env.new_object(
        DRAG_SHADOW_BUILDER,
        jni_sig!("(Landroid/view/View;)V"),
        &[JValue::Object(view)],
    )?;
    let flags = static_int_of(env, VIEW, jni_str!("DRAG_FLAG_GLOBAL"))?;
    let started = (env.call_method(
        view,
        jni_str!("startDragAndDrop"),
        jni_sig!(
            "(Landroid/content/ClipData;Landroid/view/View$DragShadowBuilder;Ljava/lang/Object;I)Z"
        ),
        &[
            JValue::Object(&clip),
            JValue::Object(&shadow),
            JValue::Object(&JObject::null()),
            JValue::Int(flags),
        ],
    ))
    .and_then(JValueOwned::z)?;
    if started {
        Ok(())
    } else {
        Err(DragCallFailure::Refused)
    }
}

fn cancel_drag_and_drop(env: &mut Env<'_>, view: &JObject<'_>) -> Result<(), DragCallFailure> {
    (env.call_method(view, jni_str!("cancelDragAndDrop"), jni_sig!("()V"), &[]))
        .and_then(JValueOwned::v)?;
    Ok(())
}
