// SPDX-License-Identifier: GPL-3.0-only
use crate::JavaObjectError;
use crate::java_object_error::ensure_no_exception;
use crate::theme_fonts_jni::themed_families_of;
use jni::objects::{JObject, JString};
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::sys::{jboolean, jfloat, jint};
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::AnimatorScaleReading;
use lavashell_aosp_host::GestureReading;
use lavashell_aosp_host::LayoutDirectionReading;
use lavashell_aosp_host::ScrollFactorReading;
use lavashell_aosp_host::ScrollPhysicsReading;
use lavashell_aosp_host::SystemColorsReading;
use lavashell_aosp_host::{ConfigurationReading, HostConfiguration};
use lavashell_aosp_host::{DisplayReading, HostDisplay};
use lavashell_core::platform::AnimationSpeed;
use lavashell_core::units::{Dp, Px, RefreshRate, Sp};
use std::path::PathBuf;

const REFERENCES_PER_LOCALE: usize = 2;
const SCREEN_AXES: usize = 2;
const TYPED_VALUE: &JNIStr = jni_str!("android/util/TypedValue");
pub(crate) const VIEW: &JNIStr = jni_str!("android/view/View");
const VIEW_CONFIGURATION: &JNIStr = jni_str!("android/view/ViewConfiguration");
const GLOBAL_SETTINGS: &JNIStr = jni_str!("android/provider/Settings$Global");
const VALUE_ANIMATOR: &JNIStr = jni_str!("android/animation/ValueAnimator");
// https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/1dbb6099f7504ed20d4715ecdc16d6bb86c97989
const UNSET_ANIMATOR_DURATION_SCALE: jfloat = 1.0;
// https://api.github.com/repos/aosp-mirror/platform_frameworks_base/git/blobs/9087a9a48a750a9e431faf97e9521d0e30437f93
const FONT_SCALE_CONVERTER_TABLE_SIZES: [jfloat; 9] =
    [8.0, 10.0, 12.0, 14.0, 18.0, 20.0, 24.0, 30.0, 100.0];

pub fn display_of(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> Result<HostDisplay, JavaObjectError> {
    ensure_no_exception(env)?;
    HostDisplay::try_from(read_display(env, context).map_err(JavaObjectError::ReadDisplay)?)
        .map_err(JavaObjectError::ConvertDensity)
}

pub fn configuration_of(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> Result<HostConfiguration, JavaObjectError> {
    ensure_no_exception(env)?;
    let reading = read_configuration(env, context).map_err(JavaObjectError::ReadConfiguration)?;
    Ok(HostConfiguration::from(reading))
}

pub fn cache_directory_of(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> Result<Option<PathBuf>, JavaObjectError> {
    ensure_no_exception(env)?;
    (read_cache_directory(env, context))
        .map(|directory| directory.map(PathBuf::from))
        .map_err(JavaObjectError::ReadCacheDirectory)
}

fn read_cache_directory(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> jni::errors::Result<Option<String>> {
    let directory = object_of(
        env,
        context,
        jni_str!("getCacheDir"),
        jni_sig!("()Ljava/io/File;"),
    )?;
    if directory.as_raw().is_null() {
        return Ok(None);
    }
    let path = object_of(
        env,
        &directory,
        jni_str!("getAbsolutePath"),
        jni_sig!("()Ljava/lang/String;"),
    )?;
    if path.as_raw().is_null() {
        return Ok(None);
    }
    env.cast_local::<JString>(path)?
        .try_to_string(env)
        .map(Some)
}

pub fn animation_speed_of(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> Result<AnimationSpeed, JavaObjectError> {
    ensure_no_exception(env)?;
    let reading = read_animator_scale(env, context).map_err(JavaObjectError::ReadAnimatorScale)?;
    reading
        .animation_speed()
        .map_err(JavaObjectError::ConvertAnimatorDurationScale)
}

fn read_animator_scale(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> jni::errors::Result<AnimatorScaleReading> {
    Ok(AnimatorScaleReading {
        animators_enabled: env
            .call_static_method(
                VALUE_ANIMATOR,
                jni_str!("areAnimatorsEnabled"),
                jni_sig!("()Z"),
                &[],
            )
            .and_then(JValueOwned::z)?,
        duration_scale_setting: animator_duration_scale_setting_of(env, context)?,
    })
}

fn animator_duration_scale_setting_of(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> jni::errors::Result<jfloat> {
    let resolver = object_of(
        env,
        context,
        jni_str!("getContentResolver"),
        jni_sig!("()Landroid/content/ContentResolver;"),
    )?;
    let name = env
        .get_static_field(
            GLOBAL_SETTINGS,
            jni_str!("ANIMATOR_DURATION_SCALE"),
            jni_sig!("Ljava/lang/String;"),
        )?
        .l()?;
    let arguments = [
        JValue::Object(&resolver),
        JValue::Object(&name),
        JValue::Float(UNSET_ANIMATOR_DURATION_SCALE),
    ];
    env.call_static_method(
        GLOBAL_SETTINGS,
        jni_str!("getFloat"),
        jni_sig!("(Landroid/content/ContentResolver;Ljava/lang/String;F)F"),
        &arguments,
    )
    .and_then(JValueOwned::f)
}

fn read_display(env: &mut Env<'_>, context: &JObject<'_>) -> jni::errors::Result<DisplayReading> {
    let bounds = maximum_window_bounds(env, context)?;
    let width = int_of(env, &bounds, jni_str!("width"))?;
    let height = int_of(env, &bounds, jni_str!("height"))?;
    let resources = resources_of(env, context)?;
    let metrics = display_metrics_of(env, &resources)?;
    let density_dpi = env
        .get_field(&metrics, jni_str!("densityDpi"), jni_sig!("I"))
        .and_then(JValueOwned::i)?;
    let display = object_of(
        env,
        context,
        jni_str!("getDisplay"),
        jni_sig!("()Landroid/view/Display;"),
    )?;
    let refresh_rate_hz = float_of(env, &display, jni_str!("getRefreshRate"))?;
    Ok(DisplayReading {
        width: Px::new(f64::from(width)),
        height: Px::new(f64::from(height)),
        density_dpi: f64::from(density_dpi),
        refresh_rate: RefreshRate::from_hertz(f64::from(refresh_rate_hz)),
    })
}

fn maximum_window_bounds<'local>(
    env: &mut Env<'local>,
    context: &JObject<'_>,
) -> jni::errors::Result<JObject<'local>> {
    let class = env.find_class(jni_str!("android/view/WindowManager"))?;
    let manager = env
        .call_method(
            context,
            jni_str!("getSystemService"),
            jni_sig!("(Ljava/lang/Class;)Ljava/lang/Object;"),
            &[JValue::from(&class)],
        )?
        .l()?;
    let metrics = object_of(
        env,
        &manager,
        jni_str!("getMaximumWindowMetrics"),
        jni_sig!("()Landroid/view/WindowMetrics;"),
    )?;
    object_of(
        env,
        &metrics,
        jni_str!("getBounds"),
        jni_sig!("()Landroid/graphics/Rect;"),
    )
}

pub(crate) fn object_of<'local>(
    env: &mut Env<'local>,
    object: &JObject<'_>,
    method: &JNIStr,
    signature: MethodSignature<'_, '_>,
) -> jni::errors::Result<JObject<'local>> {
    env.call_method(object, method, signature, &[])?.l()
}

pub(crate) fn location_on_screen(
    env: &mut Env<'_>,
    view: &JObject<'_>,
) -> jni::errors::Result<[jint; SCREEN_AXES]> {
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
    Ok(on_screen)
}

pub(crate) fn int_of(
    env: &mut Env<'_>,
    object: &JObject<'_>,
    method: &JNIStr,
) -> jni::errors::Result<jint> {
    (env.call_method(object, method, jni_sig!("()I"), &[])).and_then(JValueOwned::i)
}

pub(crate) fn float_of(
    env: &mut Env<'_>,
    object: &JObject<'_>,
    method: &JNIStr,
) -> jni::errors::Result<jfloat> {
    (env.call_method(object, method, jni_sig!("()F"), &[])).and_then(JValueOwned::f)
}

pub(crate) fn bool_of(
    env: &mut Env<'_>,
    object: &JObject<'_>,
    method: &JNIStr,
) -> jni::errors::Result<jboolean> {
    (env.call_method(object, method, jni_sig!("()Z"), &[])).and_then(JValueOwned::z)
}

fn read_configuration(
    env: &mut Env<'_>,
    context: &JObject<'_>,
) -> jni::errors::Result<ConfigurationReading> {
    let resources = resources_of(env, context)?;
    let configuration = object_of(
        env,
        &resources,
        jni_str!("getConfiguration"),
        jni_sig!("()Landroid/content/res/Configuration;"),
    )?;
    let metrics = display_metrics_of(env, &resources)?;
    let pixels_per_dp = pixels_per_dp_of(env, &metrics)?;
    let view_configuration = view_configuration_of(env, context)?;
    Ok(ConfigurationReading {
        night_mode_active: bool_of(env, &configuration, jni_str!("isNightModeActive"))?,
        language_tags: language_tags(env, &configuration)?,
        text_sizes: text_sizes(env, &metrics, pixels_per_dp)?,
        layout_direction: layout_direction_reading(env, &configuration)?,
        gestures: gesture_reading(env, &view_configuration, pixels_per_dp)?,
        scroll_physics: scroll_physics_reading(env, &view_configuration, pixels_per_dp)?,
        scroll_factors: scroll_factor_reading(env, &view_configuration)?,
        system_colors: SystemColorsReading::read(|resource| color_int_of(env, context, resource))?,
        themed_families: themed_families_of(env, context),
    })
}

fn view_configuration_of<'local>(
    env: &mut Env<'local>,
    context: &JObject<'_>,
) -> jni::errors::Result<JObject<'local>> {
    env.call_static_method(
        VIEW_CONFIGURATION,
        jni_str!("get"),
        jni_sig!("(Landroid/content/Context;)Landroid/view/ViewConfiguration;"),
        &[JValue::Object(context)],
    )?
    .l()
}

fn gesture_reading(
    env: &mut Env<'_>,
    view_configuration: &JObject<'_>,
    pixels_per_dp: jfloat,
) -> jni::errors::Result<GestureReading> {
    let slop_pixels = int_of(env, view_configuration, jni_str!("getScaledTouchSlop"))?;
    Ok(GestureReading {
        slop: Dp::new(f64::from(slop_pixels) / f64::from(pixels_per_dp)),
        long_press_milliseconds: static_method_int_of(
            env,
            VIEW_CONFIGURATION,
            jni_str!("getLongPressTimeout"),
        )?,
        double_tap_milliseconds: static_method_int_of(
            env,
            VIEW_CONFIGURATION,
            jni_str!("getDoubleTapTimeout"),
        )?,
    })
}

fn scroll_physics_reading(
    env: &mut Env<'_>,
    view_configuration: &JObject<'_>,
    pixels_per_dp: jfloat,
) -> jni::errors::Result<ScrollPhysicsReading> {
    Ok(ScrollPhysicsReading {
        minimum_fling_pixels_per_second: int_of(
            env,
            view_configuration,
            jni_str!("getScaledMinimumFlingVelocity"),
        )?,
        maximum_fling_pixels_per_second: int_of(
            env,
            view_configuration,
            jni_str!("getScaledMaximumFlingVelocity"),
        )?,
        scroll_friction: (env.call_static_method(
            VIEW_CONFIGURATION,
            jni_str!("getScrollFriction"),
            jni_sig!("()F"),
            &[],
        ))
        .and_then(JValueOwned::f)?,
        pixels_per_dp,
    })
}

fn scroll_factor_reading(
    env: &mut Env<'_>,
    view_configuration: &JObject<'_>,
) -> jni::errors::Result<ScrollFactorReading> {
    Ok(ScrollFactorReading {
        horizontal_pixels: float_of(
            env,
            view_configuration,
            jni_str!("getScaledHorizontalScrollFactor"),
        )?,
        vertical_pixels: float_of(
            env,
            view_configuration,
            jni_str!("getScaledVerticalScrollFactor"),
        )?,
    })
}

fn color_int_of(
    env: &mut Env<'_>,
    context: &JObject<'_>,
    resource: jint,
) -> jni::errors::Result<jint> {
    (env.call_method(
        context,
        jni_str!("getColor"),
        jni_sig!("(I)I"),
        &[JValue::Int(resource)],
    ))
    .and_then(JValueOwned::i)
}

fn language_tags(
    env: &mut Env<'_>,
    configuration: &JObject<'_>,
) -> jni::errors::Result<Vec<String>> {
    let list = object_of(
        env,
        configuration,
        jni_str!("getLocales"),
        jni_sig!("()Landroid/os/LocaleList;"),
    )?;
    let count = int_of(env, &list, jni_str!("size"))?;
    (0..count)
        .map(|index| language_tag(env, &list, index))
        .collect()
}

fn pixels_per_dp_of(env: &mut Env<'_>, metrics: &JObject<'_>) -> jni::errors::Result<jfloat> {
    let dip = static_int_of(env, TYPED_VALUE, jni_str!("COMPLEX_UNIT_DIP"))?;
    applied_dimension(env, metrics, dip, 1.0)
}

fn text_sizes(
    env: &mut Env<'_>,
    metrics: &JObject<'_>,
    pixels_per_dp: jfloat,
) -> jni::errors::Result<Vec<(Sp, Dp)>> {
    let sp = static_int_of(env, TYPED_VALUE, jni_str!("COMPLEX_UNIT_SP"))?;
    (FONT_SCALE_CONVERTER_TABLE_SIZES.into_iter())
        .map(|size| {
            let pixels = applied_dimension(env, metrics, sp, size)?;
            let scaled = Dp::new(f64::from(pixels / pixels_per_dp));
            Ok((Sp::new(f64::from(size)), scaled))
        })
        .collect()
}

fn applied_dimension(
    env: &mut Env<'_>,
    metrics: &JObject<'_>,
    unit: jint,
    value: jfloat,
) -> jni::errors::Result<jfloat> {
    let arguments = [
        JValue::Int(unit),
        JValue::Float(value),
        JValue::Object(metrics),
    ];
    env.call_static_method(
        TYPED_VALUE,
        jni_str!("applyDimension"),
        jni_sig!("(IFLandroid/util/DisplayMetrics;)F"),
        &arguments,
    )
    .and_then(JValueOwned::f)
}

fn layout_direction_reading(
    env: &mut Env<'_>,
    configuration: &JObject<'_>,
) -> jni::errors::Result<LayoutDirectionReading> {
    Ok(LayoutDirectionReading {
        direction: int_of(env, configuration, jni_str!("getLayoutDirection"))?,
        left_to_right: static_int_of(env, VIEW, jni_str!("LAYOUT_DIRECTION_LTR"))?,
        right_to_left: static_int_of(env, VIEW, jni_str!("LAYOUT_DIRECTION_RTL"))?,
    })
}

pub(crate) fn static_int_of(
    env: &mut Env<'_>,
    class: &JNIStr,
    field: &JNIStr,
) -> jni::errors::Result<jint> {
    (env.get_static_field(class, field, jni_sig!("I"))).and_then(JValueOwned::i)
}

fn static_method_int_of(
    env: &mut Env<'_>,
    class: &JNIStr,
    method: &JNIStr,
) -> jni::errors::Result<jint> {
    (env.call_static_method(class, method, jni_sig!("()I"), &[])).and_then(JValueOwned::i)
}

fn display_metrics_of<'local>(
    env: &mut Env<'local>,
    resources: &JObject<'_>,
) -> jni::errors::Result<JObject<'local>> {
    object_of(
        env,
        resources,
        jni_str!("getDisplayMetrics"),
        jni_sig!("()Landroid/util/DisplayMetrics;"),
    )
}

fn resources_of<'local>(
    env: &mut Env<'local>,
    context: &JObject<'_>,
) -> jni::errors::Result<JObject<'local>> {
    object_of(
        env,
        context,
        jni_str!("getResources"),
        jni_sig!("()Landroid/content/res/Resources;"),
    )
}

fn language_tag(env: &mut Env<'_>, list: &JObject<'_>, index: jint) -> jni::errors::Result<String> {
    env.with_local_frame(REFERENCES_PER_LOCALE, |env| {
        let locale = env
            .call_method(
                list,
                jni_str!("get"),
                jni_sig!("(I)Ljava/util/Locale;"),
                &[JValue::Int(index)],
            )?
            .l()?;
        let tag = object_of(
            env,
            &locale,
            jni_str!("toLanguageTag"),
            jni_sig!("()Ljava/lang/String;"),
        )?;
        env.cast_local::<JString>(tag)?.try_to_string(env)
    })
}
