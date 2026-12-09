// SPDX-License-Identifier: GPL-3.0-only
use super::{
    AccessibilityBindingError, NODE_INFO, call_void, node_action_of, offset_of, package_name_of,
    virtual_view_id_of,
};
use crate::host_jni::{VIEW, location_on_screen, object_of, static_int_of};
use jni::objects::JObject;
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::sys::{jfloat, jint};
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{
    AccessibleActionKind, AccessibleNode, AccessibleState, AccessibleView, LiveRegion, NodeClass,
    RangeValue, WindowRect,
};
use num_traits::ToPrimitive;
use std::collections::BTreeSet;
use std::ops::Range;

const RANGE_INFO: &JNIStr = jni_str!("android/view/accessibility/AccessibilityNodeInfo$RangeInfo");
const RECT: &JNIStr = jni_str!("android/graphics/Rect");
const REFERENCES_PER_CHILD: usize = 0;
const REFERENCES_PER_ACTION: usize = 1;

#[derive(Debug, thiserror::Error)]
enum NodeInfoFailure {
    #[error(transparent)]
    Framework(#[from] jni::errors::Error),
    #[error(transparent)]
    Binding(#[from] AccessibilityBindingError),
}

struct WholePixels {
    left: jint,
    top: jint,
    right: jint,
    bottom: jint,
}

struct RangeArguments {
    min: jfloat,
    max: jfloat,
    current: jfloat,
}

struct NodeArguments<'node> {
    node: &'node AccessibleNode,
    bounds: Option<WholePixels>,
    selection: Option<Range<jint>>,
    range: Option<RangeArguments>,
}

pub fn new_accessibility_node_info<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
    node: &AccessibleNode,
) -> Result<JObject<'local>, AccessibilityBindingError> {
    if view.as_raw().is_null() {
        return Err(AccessibilityBindingError::NullView);
    }
    let arguments = node_arguments(node)?;
    build_node_info(env, view, &arguments).map_err(|failure| match failure {
        NodeInfoFailure::Framework(failure) => AccessibilityBindingError::BuildNodeInfo(failure),
        NodeInfoFailure::Binding(failure) => failure,
    })
}

fn node_arguments(node: &AccessibleNode) -> Result<NodeArguments<'_>, AccessibilityBindingError> {
    let selection = match &node.utf16_selection {
        Some(selection) => Some(offset_of(selection.start)?..offset_of(selection.end)?),
        None => None,
    };
    Ok(NodeArguments {
        node,
        bounds: node.bounds.map(whole_pixels_of).transpose()?,
        selection,
        range: node.range.map(range_arguments_of).transpose()?,
    })
}

fn whole_pixels_of(bounds: WindowRect) -> Result<WholePixels, AccessibilityBindingError> {
    let pixel = |coordinate: f64, rounded: fn(f64) -> f64| {
        (rounded(coordinate).to_i32())
            .ok_or(AccessibilityBindingError::CoordinateOutOfRange(coordinate))
    };
    Ok(WholePixels {
        left: pixel(bounds.left.get(), f64::floor)?,
        top: pixel(bounds.top.get(), f64::floor)?,
        right: pixel(bounds.right.get(), f64::ceil)?,
        bottom: pixel(bounds.bottom.get(), f64::ceil)?,
    })
}

fn range_arguments_of(range: RangeValue) -> Result<RangeArguments, AccessibilityBindingError> {
    let narrowed = |value: f64| {
        (value.to_f32())
            .filter(|narrowed| narrowed.is_finite())
            .ok_or(AccessibilityBindingError::RangeValueOutOfRange(value))
    };
    Ok(RangeArguments {
        min: narrowed(range.min)?,
        max: narrowed(range.max)?,
        current: narrowed(range.current)?,
    })
}

fn build_node_info<'local>(
    env: &mut Env<'local>,
    view: &JObject<'_>,
    arguments: &NodeArguments<'_>,
) -> Result<JObject<'local>, NodeInfoFailure> {
    let node = arguments.node;
    let id = virtual_view_id_of(env, node.view)?;
    let info = env.new_object(
        NODE_INFO,
        jni_sig!("(Landroid/view/View;I)V"),
        &[JValue::Object(view), JValue::Int(id)],
    )?;
    let filled = FilledNodeInfo { info: &info, view };
    match node.view {
        AccessibleView::Host => filled.describe_host_view(env, &node.actions)?,
        AccessibleView::Virtual(_) => filled.describe_virtual_view(env, node.parent)?,
    }
    for child in &node.children {
        env.with_local_frame(REFERENCES_PER_CHILD, |env| {
            filled.point_at_view(env, jni_str!("addChild"), *child)
        })?;
    }
    if let Some(bounds) = &arguments.bounds {
        filled.place_on_screen(env, bounds)?;
    }
    let class = class_name_of(env, node.class)?;
    filled.set(env, jni_str!("setClassName"), JValue::Object(&class))?;
    filled.write_texts(env, node)?;
    filled.write_states(env, node)?;
    if let Some(selection) = &arguments.selection {
        filled.call(
            env,
            jni_str!("setTextSelection"),
            jni_sig!("(II)V"),
            &[JValue::Int(selection.start), JValue::Int(selection.end)],
        )?;
    }
    let live_region = static_int_of(env, VIEW, live_region_field(node.live_region))?;
    filled.call(
        env,
        jni_str!("setLiveRegion"),
        jni_sig!("(I)V"),
        &[JValue::Int(live_region)],
    )?;
    if let Some(range) = &arguments.range {
        filled.write_range(env, range)?;
    }
    for kind in &node.actions {
        env.with_local_frame(REFERENCES_PER_ACTION, |env| filled.add_action(env, *kind))?;
    }
    Ok(info)
}

struct FilledNodeInfo<'info, 'local, 'view, 'view_local> {
    info: &'info JObject<'local>,
    view: &'view JObject<'view_local>,
}

impl FilledNodeInfo<'_, '_, '_, '_> {
    fn call(
        &self,
        env: &mut Env<'_>,
        method: &JNIStr,
        signature: MethodSignature<'_, '_>,
        arguments: &[JValue<'_>],
    ) -> jni::errors::Result<()> {
        call_void(env, self.info, method, signature, arguments)
    }

    fn set(&self, env: &mut Env<'_>, method: &JNIStr, text: JValue<'_>) -> jni::errors::Result<()> {
        self.call(
            env,
            method,
            jni_sig!("(Ljava/lang/CharSequence;)V"),
            &[text],
        )
    }

    fn set_flag(&self, env: &mut Env<'_>, method: &JNIStr, holds: bool) -> jni::errors::Result<()> {
        self.call(env, method, jni_sig!("(Z)V"), &[JValue::Bool(holds)])
    }

    fn point_at_view(
        &self,
        env: &mut Env<'_>,
        method: &JNIStr,
        target: AccessibleView,
    ) -> jni::errors::Result<()> {
        let id = virtual_view_id_of(env, target)?;
        self.call(
            env,
            method,
            jni_sig!("(Landroid/view/View;I)V"),
            &[JValue::Object(self.view), JValue::Int(id)],
        )
    }

    fn describe_virtual_view(
        &self,
        env: &mut Env<'_>,
        parent: Option<AccessibleView>,
    ) -> jni::errors::Result<()> {
        if let Some(parent) = parent {
            self.point_at_view(env, jni_str!("setParent"), parent)?;
        }
        let package = package_name_of(env, self.view)?;
        self.set(env, jni_str!("setPackageName"), JValue::Object(&package))?;
        self.set_flag(env, jni_str!("setVisibleToUser"), true)
    }

    fn place_on_screen(
        &self,
        env: &mut Env<'_>,
        bounds: &WholePixels,
    ) -> Result<(), NodeInfoFailure> {
        let [x, y] = location_on_screen(env, self.view)?;
        let on_screen = |coordinate: jint, offset: jint| {
            (coordinate.checked_add(offset))
                .ok_or(AccessibilityBindingError::ScreenCoordinateOutOfRange { coordinate, offset })
        };
        let rect = env.new_object(
            RECT,
            jni_sig!("(IIII)V"),
            &[
                JValue::Int(on_screen(bounds.left, x)?),
                JValue::Int(on_screen(bounds.top, y)?),
                JValue::Int(on_screen(bounds.right, x)?),
                JValue::Int(on_screen(bounds.bottom, y)?),
            ],
        )?;
        Ok(self.call(
            env,
            jni_str!("setBoundsInScreen"),
            jni_sig!("(Landroid/graphics/Rect;)V"),
            &[JValue::Object(&rect)],
        )?)
    }

    fn describe_host_view(
        &self,
        env: &mut Env<'_>,
        offered: &BTreeSet<AccessibleActionKind>,
    ) -> jni::errors::Result<()> {
        call_void(
            env,
            self.view,
            jni_str!("onInitializeAccessibilityNodeInfo"),
            jni_sig!("(Landroid/view/accessibility/AccessibilityNodeInfo;)V"),
            &[JValue::Object(self.info)],
        )?;
        let unoffered =
            (AccessibleActionKind::ALL.into_iter()).filter(|kind| !offered.contains(kind));
        for kind in unoffered {
            env.with_local_frame(REFERENCES_PER_ACTION, |env| self.remove_action(env, kind))?;
        }
        Ok(())
    }

    fn add_action(&self, env: &mut Env<'_>, kind: AccessibleActionKind) -> jni::errors::Result<()> {
        let action = node_action_of(env, kind)?;
        self.call(
            env,
            jni_str!("addAction"),
            jni_sig!("(Landroid/view/accessibility/AccessibilityNodeInfo$AccessibilityAction;)V"),
            &[JValue::Object(&action)],
        )
    }

    fn remove_action(
        &self,
        env: &mut Env<'_>,
        kind: AccessibleActionKind,
    ) -> jni::errors::Result<()> {
        let action = node_action_of(env, kind)?;
        let removed = (env.call_method(
            self.info,
            jni_str!("removeAction"),
            jni_sig!("(Landroid/view/accessibility/AccessibilityNodeInfo$AccessibilityAction;)Z"),
            &[JValue::Object(&action)],
        ))
        .and_then(JValueOwned::z)?;
        if removed {
            log::debug!(
                "the host view dropped the framework action {kind:?} that its node does not offer"
            );
        }
        Ok(())
    }

    fn write_texts(&self, env: &mut Env<'_>, node: &AccessibleNode) -> jni::errors::Result<()> {
        let texts = [
            (jni_str!("setText"), &node.text),
            (jni_str!("setContentDescription"), &node.content_description),
            (jni_str!("setHintText"), &node.hint),
        ];
        for (method, text) in texts {
            if let Some(text) = text {
                let text = env.new_string(text)?;
                self.set(env, method, JValue::Object(&text))?;
            }
        }
        Ok(())
    }

    fn write_states(&self, env: &mut Env<'_>, node: &AccessibleNode) -> jni::errors::Result<()> {
        let holds = |state| node.states.contains(&state);
        let offers = |kind| node.actions.contains(&kind);
        let flags = [
            (jni_str!("setEnabled"), !holds(AccessibleState::Disabled)),
            (jni_str!("setFocusable"), holds(AccessibleState::Focusable)),
            (jni_str!("setFocused"), holds(AccessibleState::Focused)),
            (
                jni_str!("setAccessibilityFocused"),
                holds(AccessibleState::AccessibilityFocused),
            ),
            (jni_str!("setCheckable"), holds(AccessibleState::Checkable)),
            (jni_str!("setChecked"), holds(AccessibleState::Checked)),
            (jni_str!("setSelected"), holds(AccessibleState::Selected)),
            (jni_str!("setEditable"), holds(AccessibleState::Editable)),
            (jni_str!("setPassword"), holds(AccessibleState::Password)),
            (jni_str!("setHeading"), holds(AccessibleState::Heading)),
            (jni_str!("setMultiLine"), holds(AccessibleState::Multiline)),
            (
                jni_str!("setClickable"),
                offers(AccessibleActionKind::Click),
            ),
            (
                jni_str!("setLongClickable"),
                offers(AccessibleActionKind::LongClick),
            ),
            (
                jni_str!("setScrollable"),
                offers(AccessibleActionKind::ScrollForward)
                    || offers(AccessibleActionKind::ScrollBackward),
            ),
        ];
        for (method, flag) in flags {
            self.set_flag(env, method, flag)?;
        }
        Ok(())
    }

    fn write_range(&self, env: &mut Env<'_>, range: &RangeArguments) -> jni::errors::Result<()> {
        let float = static_int_of(env, RANGE_INFO, jni_str!("RANGE_TYPE_FLOAT"))?;
        let info = env.new_object(
            RANGE_INFO,
            jni_sig!("(IFFF)V"),
            &[
                JValue::Int(float),
                JValue::Float(range.min),
                JValue::Float(range.max),
                JValue::Float(range.current),
            ],
        )?;
        self.call(
            env,
            jni_str!("setRangeInfo"),
            jni_sig!("(Landroid/view/accessibility/AccessibilityNodeInfo$RangeInfo;)V"),
            &[JValue::Object(&info)],
        )
    }
}

fn class_name_of<'local>(
    env: &mut Env<'local>,
    class: NodeClass,
) -> jni::errors::Result<JObject<'local>> {
    let class = env.find_class(class_path(class))?;
    object_of(
        env,
        &class,
        jni_str!("getName"),
        jni_sig!("()Ljava/lang/String;"),
    )
}

fn class_path(class: NodeClass) -> &'static JNIStr {
    match class {
        NodeClass::View => jni_str!("android/view/View"),
        NodeClass::ViewGroup => jni_str!("android/view/ViewGroup"),
        NodeClass::TextView => jni_str!("android/widget/TextView"),
        NodeClass::EditText => jni_str!("android/widget/EditText"),
        NodeClass::Button => jni_str!("android/widget/Button"),
        NodeClass::CheckBox => jni_str!("android/widget/CheckBox"),
        NodeClass::RadioButton => jni_str!("android/widget/RadioButton"),
        NodeClass::Switch => jni_str!("android/widget/Switch"),
        NodeClass::SeekBar => jni_str!("android/widget/SeekBar"),
        NodeClass::ProgressBar => jni_str!("android/widget/ProgressBar"),
        NodeClass::ImageView => jni_str!("android/widget/ImageView"),
        NodeClass::ListView => jni_str!("android/widget/ListView"),
        NodeClass::GridView => jni_str!("android/widget/GridView"),
        NodeClass::ScrollView => jni_str!("android/widget/ScrollView"),
        NodeClass::HorizontalScrollView => jni_str!("android/widget/HorizontalScrollView"),
        NodeClass::Spinner => jni_str!("android/widget/Spinner"),
        NodeClass::TabWidget => jni_str!("android/widget/TabWidget"),
    }
}

fn live_region_field(live_region: LiveRegion) -> &'static JNIStr {
    match live_region {
        LiveRegion::Off => jni_str!("ACCESSIBILITY_LIVE_REGION_NONE"),
        LiveRegion::Polite => jni_str!("ACCESSIBILITY_LIVE_REGION_POLITE"),
        LiveRegion::Assertive => jni_str!("ACCESSIBILITY_LIVE_REGION_ASSERTIVE"),
    }
}
