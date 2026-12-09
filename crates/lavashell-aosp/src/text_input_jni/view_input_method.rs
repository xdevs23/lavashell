// SPDX-License-Identifier: GPL-3.0-only
use super::{TextInputBindingError, offset_of, offsets_of};
use crate::host_jni::{object_of, static_int_of};
use crate::java_object_error::CONTEXT;
use crate::ui_thread::{UiThread, UiThreadError};
use jni::objects::JObject;
use jni::refs::Global;
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::sys::{jfloat, jint};
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{AnchoredSelection, ComposingText, CursorAnchor, InputMethodControl};
use lavashell_core::prelude::Px;
use lavashell_error_chain::message_chain;
use num_traits::ToPrimitive;
use std::ops::Range;
use std::sync::Arc;

const VIEW: &JNIStr = jni_str!("android/view/View");
const CURSOR_ANCHOR_INFO: &JNIStr = jni_str!("android/view/inputmethod/CursorAnchorInfo");
const CURSOR_ANCHOR_INFO_BUILDER: &JNIStr =
    jni_str!("android/view/inputmethod/CursorAnchorInfo$Builder");
const MATRIX: &JNIStr = jni_str!("android/graphics/Matrix");

const NO_COMPOSITION: jint = -1;
const NO_FLAGS: jint = 0;
const SCREEN_AXES: usize = 2;

pub struct ViewInputMethod {
    ui_thread: UiThread,
    target: Arc<EditedView>,
}

struct EditedView {
    view: Global<JObject<'static>>,
    manager: Global<JObject<'static>>,
}

#[derive(Clone, Copy, Debug)]
enum InputMethodCall {
    RestartInput,
    ShowSoftInput,
    HideSoftInput,
    UpdateSelection,
    UpdateCursorAnchor,
}

#[derive(Debug, thiserror::Error)]
pub enum ViewInputMethodError {
    #[error("the view is null")]
    NullView,
    #[error("cannot check whether the object is a view")]
    ViewClass(#[source] jni::errors::Error),
    #[error("the object is not a view")]
    NotAView,
    #[error("cannot read the input method service from the view")]
    ReadInputMethodService(#[source] jni::errors::Error),
    #[error("the view does not provide an input method service")]
    NoInputMethodService,
}

#[derive(Debug, thiserror::Error)]
enum ArgumentFailure {
    #[error(transparent)]
    Offset(#[from] TextInputBindingError),
    #[error("the window coordinate {0} is outside the coordinates the input method supports")]
    CoordinateOutOfRange(f64),
}

#[derive(Debug, thiserror::Error)]
enum CallFailure {
    #[error("a call into the virtual machine failed")]
    Framework(#[from] jni::errors::Error),
    #[error("the view is at the screen coordinate {0}, which a float cannot represent exactly")]
    ScreenLocation(jint),
}

#[derive(Debug, thiserror::Error)]
enum InputMethodFailure {
    #[error("cannot post the call {0:?} to the UI thread")]
    Post(InputMethodCall, #[source] UiThreadError),
    #[error("the call {0:?} to the input method manager failed")]
    Call(InputMethodCall, #[source] CallFailure),
    #[error("cannot convert the arguments for the call {0:?}")]
    Convert(InputMethodCall, #[source] ArgumentFailure),
}

struct CaretPlacement {
    left: jfloat,
    top: jfloat,
    bottom: jfloat,
}

struct AnchorArguments {
    caret: CaretPlacement,
    selection: Option<Range<jint>>,
    composing: Option<(jint, String)>,
}

impl ViewInputMethod {
    pub fn new(
        env: &mut Env<'_>,
        view: &JObject<'_>,
        ui_thread: UiThread,
    ) -> Result<Self, ViewInputMethodError> {
        if view.as_raw().is_null() {
            return Err(ViewInputMethodError::NullView);
        }
        if !(env.is_instance_of(view, VIEW)).map_err(ViewInputMethodError::ViewClass)? {
            return Err(ViewInputMethodError::NotAView);
        }
        let target = (read_edited_view(env, view))
            .map_err(ViewInputMethodError::ReadInputMethodService)?
            .ok_or(ViewInputMethodError::NoInputMethodService)?;
        Ok(Self {
            ui_thread,
            target: Arc::new(target),
        })
    }

    fn post(
        &self,
        call: InputMethodCall,
        task: impl FnOnce(&mut Env<'_>, &EditedView) -> Result<(), CallFailure> + Send + 'static,
    ) {
        let target = Arc::clone(&self.target);
        let posted = self.ui_thread.post(move |env| {
            if let Err(failure) = task(env, &target) {
                let failure = match (failure, env.exception_catch()) {
                    (CallFailure::Framework(_), Err(caught)) => CallFailure::Framework(caught),
                    (failure, _) => failure,
                };
                log::warn!("{}", message_chain(InputMethodFailure::Call(call, failure)));
            }
        });
        if let Err(failure) = posted {
            log::warn!("{}", message_chain(InputMethodFailure::Post(call, failure)));
        }
    }

    fn post_converted<T: Send + 'static>(
        &self,
        call: InputMethodCall,
        arguments: Result<T, ArgumentFailure>,
        task: impl FnOnce(&mut Env<'_>, &EditedView, T) -> Result<(), CallFailure> + Send + 'static,
    ) {
        match arguments {
            Ok(arguments) => self.post(call, move |env, target| task(env, target, arguments)),
            Err(failure) => {
                log::warn!(
                    "{}",
                    message_chain(InputMethodFailure::Convert(call, failure))
                );
            }
        }
    }
}

impl InputMethodControl for ViewInputMethod {
    fn restart_input(&self) {
        self.post(InputMethodCall::RestartInput, |env, target| {
            target.call_manager(
                env,
                jni_str!("restartInput"),
                jni_sig!("(Landroid/view/View;)V"),
                &[JValue::Object(target.view.as_obj())],
            )
        });
    }

    fn show_soft_input(&self) {
        self.post(InputMethodCall::ShowSoftInput, |env, target| {
            let shown = (env.call_method(
                target.manager.as_obj(),
                jni_str!("showSoftInput"),
                jni_sig!("(Landroid/view/View;I)Z"),
                &[JValue::Object(target.view.as_obj()), JValue::Int(NO_FLAGS)],
            ))
            .and_then(JValueOwned::z)?;
            if !shown {
                log::debug!("the input method manager did not show the soft input");
            }
            Ok(())
        });
    }

    fn hide_soft_input(&self) {
        self.post(InputMethodCall::HideSoftInput, |env, target| {
            let token = object_of(
                env,
                target.view.as_obj(),
                jni_str!("getWindowToken"),
                jni_sig!("()Landroid/os/IBinder;"),
            )?;
            if token.as_raw().is_null() {
                return Ok(());
            }
            let hidden = (env.call_method(
                target.manager.as_obj(),
                jni_str!("hideSoftInputFromWindow"),
                jni_sig!("(Landroid/os/IBinder;I)Z"),
                &[JValue::Object(&token), JValue::Int(NO_FLAGS)],
            ))
            .and_then(JValueOwned::z)?;
            if !hidden {
                log::debug!("the input method manager did not hide the soft input");
            }
            Ok(())
        });
    }

    fn update_selection(&self, selection: Range<u32>, composing: Option<Range<u32>>) {
        let arguments = offsets_of(&selection).and_then(|selection| {
            let composing = match composing {
                Some(composing) => offsets_of(&composing)?,
                None => NO_COMPOSITION..NO_COMPOSITION,
            };
            Ok((selection, composing))
        });
        let arguments = arguments.map_err(ArgumentFailure::from);
        self.post_converted(
            InputMethodCall::UpdateSelection,
            arguments,
            |env, target, (selection, composing)| {
                target.call_manager(
                    env,
                    jni_str!("updateSelection"),
                    jni_sig!("(Landroid/view/View;IIII)V"),
                    &[
                        JValue::Object(target.view.as_obj()),
                        JValue::Int(selection.start),
                        JValue::Int(selection.end),
                        JValue::Int(composing.start),
                        JValue::Int(composing.end),
                    ],
                )
            },
        );
    }

    fn update_cursor_anchor(&self, anchor: CursorAnchor) {
        self.post_converted(
            InputMethodCall::UpdateCursorAnchor,
            anchor_arguments(anchor),
            |env, target, arguments| {
                let info = cursor_anchor_info_of(env, target, arguments)?;
                target.call_manager(
                    env,
                    jni_str!("updateCursorAnchorInfo"),
                    jni_sig!("(Landroid/view/View;Landroid/view/inputmethod/CursorAnchorInfo;)V"),
                    &[JValue::Object(target.view.as_obj()), JValue::Object(&info)],
                )
            },
        );
    }
}

impl EditedView {
    fn call_manager(
        &self,
        env: &mut Env<'_>,
        method: &JNIStr,
        signature: MethodSignature<'_, '_>,
        arguments: &[JValue<'_>],
    ) -> Result<(), CallFailure> {
        Ok(
            (env.call_method(self.manager.as_obj(), method, signature, arguments))
                .and_then(JValueOwned::v)?,
        )
    }
}

fn read_edited_view(
    env: &mut Env<'_>,
    view: &JObject<'_>,
) -> jni::errors::Result<Option<EditedView>> {
    let context = object_of(
        env,
        view,
        jni_str!("getContext"),
        jni_sig!("()Landroid/content/Context;"),
    )?;
    let service = (env.get_static_field(
        CONTEXT,
        jni_str!("INPUT_METHOD_SERVICE"),
        jni_sig!("Ljava/lang/String;"),
    ))
    .and_then(JValueOwned::l)?;
    let manager = (env.call_method(
        &context,
        jni_str!("getSystemService"),
        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
        &[JValue::Object(&service)],
    ))
    .and_then(JValueOwned::l)?;
    if manager.as_raw().is_null() {
        return Ok(None);
    }
    Ok(Some(EditedView {
        view: env.new_global_ref(view)?,
        manager: env.new_global_ref(manager)?,
    }))
}

fn anchor_arguments(anchor: CursorAnchor) -> Result<AnchorArguments, ArgumentFailure> {
    let caret = CaretPlacement {
        left: coordinate_of(anchor.caret.left)?,
        top: coordinate_of(anchor.caret.top)?,
        bottom: coordinate_of(anchor.caret.bottom)?,
    };
    let Some(AnchoredSelection {
        selection,
        composing,
    }) = anchor.selection
    else {
        return Ok(AnchorArguments {
            caret,
            selection: None,
            composing: None,
        });
    };
    let composing = match composing {
        Some(ComposingText { start, text }) => Some((offset_of(start)?, text)),
        None => None,
    };
    Ok(AnchorArguments {
        caret,
        selection: Some(offsets_of(&selection)?),
        composing,
    })
}

fn coordinate_of(coordinate: Px) -> Result<jfloat, ArgumentFailure> {
    let coordinate = coordinate.get();
    (coordinate.to_f32())
        .filter(|narrowed| narrowed.is_finite())
        .ok_or(ArgumentFailure::CoordinateOutOfRange(coordinate))
}

fn cursor_anchor_info_of<'local>(
    env: &mut Env<'local>,
    target: &EditedView,
    arguments: AnchorArguments,
) -> Result<JObject<'local>, CallFailure> {
    let mut builder = env.new_object(CURSOR_ANCHOR_INFO_BUILDER, jni_sig!("()V"), &[])?;
    if let Some(selection) = arguments.selection {
        builder = call_builder(
            env,
            &builder,
            jni_str!("setSelectionRange"),
            jni_sig!("(II)Landroid/view/inputmethod/CursorAnchorInfo$Builder;"),
            &[JValue::Int(selection.start), JValue::Int(selection.end)],
        )?;
    }
    if let Some((start, text)) = arguments.composing {
        let text = env.new_string(text)?;
        builder = call_builder(
            env,
            &builder,
            jni_str!("setComposingText"),
            jni_sig!(
                "(ILjava/lang/CharSequence;)Landroid/view/inputmethod/CursorAnchorInfo$Builder;"
            ),
            &[JValue::Int(start), JValue::Object(&text)],
        )?;
    }
    let visible = static_int_of(env, CURSOR_ANCHOR_INFO, jni_str!("FLAG_HAS_VISIBLE_REGION"))?;
    let caret = arguments.caret;
    builder = call_builder(
        env,
        &builder,
        jni_str!("setInsertionMarkerLocation"),
        jni_sig!("(FFFFI)Landroid/view/inputmethod/CursorAnchorInfo$Builder;"),
        &[
            JValue::Float(caret.left),
            JValue::Float(caret.top),
            JValue::Float(caret.bottom),
            JValue::Float(caret.bottom),
            JValue::Int(visible),
        ],
    )?;
    let matrix = screen_matrix_of(env, target.view.as_obj())?;
    builder = call_builder(
        env,
        &builder,
        jni_str!("setMatrix"),
        jni_sig!("(Landroid/graphics/Matrix;)Landroid/view/inputmethod/CursorAnchorInfo$Builder;"),
        &[JValue::Object(&matrix)],
    )?;
    Ok(object_of(
        env,
        &builder,
        jni_str!("build"),
        jni_sig!("()Landroid/view/inputmethod/CursorAnchorInfo;"),
    )?)
}

fn call_builder<'local>(
    env: &mut Env<'local>,
    builder: &JObject<'_>,
    method: &JNIStr,
    signature: MethodSignature<'_, '_>,
    arguments: &[JValue<'_>],
) -> jni::errors::Result<JObject<'local>> {
    (env.call_method(builder, method, signature, arguments)).and_then(JValueOwned::l)
}

fn screen_matrix_of<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
) -> Result<JObject<'local>, CallFailure> {
    let location = env.new_int_array(SCREEN_AXES)?;
    (env.call_method(
        view,
        jni_str!("getLocationOnScreen"),
        jni_sig!("([I)V"),
        &[JValue::Object(&location)],
    ))
    .and_then(JValueOwned::v)?;
    let mut on_screen = [0; SCREEN_AXES];
    location.get_region(env, 0, &mut on_screen)?;
    let [x, y] = on_screen;
    let matrix = env.new_object(MATRIX, jni_sig!("()V"), &[])?;
    (env.call_method(
        &matrix,
        jni_str!("setTranslate"),
        jni_sig!("(FF)V"),
        &[
            JValue::Float(screen_coordinate_of(x)?),
            JValue::Float(screen_coordinate_of(y)?),
        ],
    ))
    .and_then(JValueOwned::v)?;
    Ok(matrix)
}

fn screen_coordinate_of(coordinate: jint) -> Result<jfloat, CallFailure> {
    (coordinate.to_f32())
        .filter(|exact| exact.to_i32() == Some(coordinate))
        .ok_or(CallFailure::ScreenLocation(coordinate))
}
