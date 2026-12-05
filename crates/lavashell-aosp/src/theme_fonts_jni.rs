// SPDX-License-Identifier: GPL-3.0-only
use crate::host_jni::{bool_of, int_of, object_of, static_int_of};
use jni::objects::{
    JByteArray, JByteBuffer, JCharArray, JIntArray, JObject, JObjectArray, JString,
};
use jni::refs::Global;
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::sys::jint;
use jni::{Env, JValue, JValueOwned, jni_sig, jni_str};
use lavashell_aosp_host::{
    AppearanceFont, DrawnStyle, ProbeStyle, TextAppearance, ThemeFontProbe, ThemedFamilies,
    face_file, read_themed_families,
};
use lavashell_core::scene::FontWeight;
use lavashell_draw_fonts::{AxisSetting, AxisTag, FaceBytes, FaceData, FaceFile, Slope};
use lavashell_error_chain::message_chain;
use num_traits::ToPrimitive;
use std::ffi::CString;
use std::num::TryFromIntError;

const CONTEXT_THEME_WRAPPER: &JNIStr = jni_str!("android/view/ContextThemeWrapper");
const STYLES: &JNIStr = jni_str!("android/R$style");
const ATTRIBUTES: &JNIStr = jni_str!("android/R$attr");
const TYPEFACE: &JNIStr = jni_str!("android/graphics/Typeface");
const PAINT: &JNIStr = jni_str!("android/graphics/Paint");
const TEXT_RUN_SHAPER: &JNIStr = jni_str!("android/graphics/text/TextRunShaper");
const FONT_STYLE: &JNIStr = jni_str!("android/graphics/fonts/FontStyle");
const SHAPE_TEXT_RUN: MethodSignature<'static, 'static> =
    jni_sig!("([CIIIIFFZLandroid/graphics/Paint;)Landroid/graphics/text/PositionedGlyphs;");
const SAMPLE: &str = "a";
const REFERENCES_PER_THEMED_CONTEXT: usize = 4;
const REFERENCES_PER_APPEARANCE: usize = 5;
const REFERENCES_PER_DRAWN_FAMILY: usize = 2;
const REFERENCES_PER_SHAPED_SAMPLE: usize = 12;
const REFERENCES_PER_AXIS: usize = 2;

#[derive(Debug, thiserror::Error)]
pub(crate) enum ThemeFontFailure {
    #[error(transparent)]
    Jni(#[from] jni::errors::Error),
    #[error("the weight {0} is no whole number that AOSP accepts")]
    ProbeWeight(f64),
    #[error("AOSP reported the font weight {0}, which lies outside the weights a font has")]
    TypefaceWeight(jint),
    #[error("AOSP shaped the sample into no glyph")]
    NoGlyph,
    #[error("AOSP reported a font file without a path")]
    NoPath,
    #[error("AOSP reported the collection index {0}, which is negative")]
    CollectionIndex(jint),
    #[error("AOSP reported a variation axis without a tag")]
    NoAxisTag,
    #[error("AOSP reported the variation axis tag {0:?}, which is not four bytes long")]
    AxisTag(String),
    #[error("a length or position does not fit the integers that JNI passes")]
    JniInteger(#[from] TryFromIntError),
}

#[derive(Debug, thiserror::Error)]
#[error("cannot wrap the Context in the default device theme")]
struct UnthemedContext(#[source] ThemeFontFailure);

pub(crate) fn themed_families_of(env: &mut Env<'_>, context: &JObject<'_>) -> ThemedFamilies {
    let read = env.with_local_frame(
        REFERENCES_PER_THEMED_CONTEXT,
        |env| -> Result<ThemedFamilies, ThemeFontFailure> {
            let mut probe = JniThemeFonts::new(env, context)?;
            Ok(read_themed_families(&mut probe))
        },
    );
    read.unwrap_or_else(|failure| {
        clear_exception(env);
        log::warn!(
            "{}, so text in every role uses its standard font",
            message_chain(UnthemedContext(failure))
        );
        ThemedFamilies::default()
    })
}

#[derive(Clone, Copy)]
struct TypefaceConstants {
    normal: jint,
    italic: jint,
    slant_italic: jint,
    heaviest: jint,
}

impl TypefaceConstants {
    fn read(env: &mut Env<'_>) -> jni::errors::Result<Self> {
        Ok(Self {
            normal: static_int_of(env, TYPEFACE, jni_str!("NORMAL"))?,
            italic: static_int_of(env, TYPEFACE, jni_str!("ITALIC"))?,
            slant_italic: static_int_of(env, FONT_STYLE, jni_str!("FONT_SLANT_ITALIC"))?,
            heaviest: static_int_of(env, FONT_STYLE, jni_str!("FONT_WEIGHT_MAX"))?,
        })
    }
}

struct StyledAttributes<'local> {
    requested: JIntArray<'local>,
    font_family: jint,
    text_style: jint,
    text_font_weight: jint,
}

impl<'local> StyledAttributes<'local> {
    fn new(env: &mut Env<'local>) -> Result<Self, ThemeFontFailure> {
        let font_family = static_int_of(env, ATTRIBUTES, jni_str!("fontFamily"))?;
        let text_style = static_int_of(env, ATTRIBUTES, jni_str!("textStyle"))?;
        let text_font_weight = static_int_of(env, ATTRIBUTES, jni_str!("textFontWeight"))?;
        let mut sorted = [font_family, text_style, text_font_weight];
        sorted.sort_unstable();
        let requested = JIntArray::new(env, sorted.len())?;
        requested.set_region(env, 0, &sorted)?;
        let index_of = |attribute: jint| {
            jint::try_from(sorted.iter().take_while(|&&id| id != attribute).count())
        };
        Ok(Self {
            font_family: index_of(font_family)?,
            text_style: index_of(text_style)?,
            text_font_weight: index_of(text_font_weight)?,
            requested,
        })
    }
}

struct ShapingSample<'local> {
    paint: JObject<'local>,
    text: JCharArray<'local>,
    length: jint,
}

impl<'local> ShapingSample<'local> {
    fn new(env: &mut Env<'local>) -> Result<Self, ThemeFontFailure> {
        let units: Vec<u16> = SAMPLE.encode_utf16().collect();
        let text = JCharArray::new(env, units.len())?;
        text.set_region(env, 0, &units)?;
        Ok(Self {
            paint: env.new_object(PAINT, jni_sig!("()V"), &[])?,
            text,
            length: jint::try_from(units.len())?,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct BufferWindow {
    address: *mut u8,
    position: jint,
    limit: jint,
}

struct CopiedFontBuffer {
    window: BufferWindow,
    _keeps_window_mapped: Global<JObject<'static>>,
    bytes: FaceBytes,
}

#[derive(Default)]
struct CopiedFontBuffers(Vec<CopiedFontBuffer>);

impl CopiedFontBuffers {
    fn bytes_of(
        &mut self,
        env: &mut Env<'_>,
        font: &JObject<'_>,
    ) -> Result<FaceBytes, ThemeFontFailure> {
        let buffer = object_of(
            env,
            font,
            jni_str!("getBuffer"),
            jni_sig!("()Ljava/nio/ByteBuffer;"),
        )?;
        let buffer = env.cast_local::<JByteBuffer>(buffer)?;
        let window = BufferWindow {
            address: env.get_direct_buffer_address(&buffer)?,
            position: int_of(env, &buffer, jni_str!("position"))?,
            limit: int_of(env, &buffer, jni_str!("limit"))?,
        };
        if let Some(copied) = self.0.iter().find(|copied| copied.window == window) {
            return Ok(copied.bytes.clone());
        }
        let bytes = FaceBytes::new(copy_buffer(env, &buffer)?);
        self.0.push(CopiedFontBuffer {
            window,
            _keeps_window_mapped: env.new_global_ref(font)?,
            bytes: bytes.clone(),
        });
        Ok(bytes)
    }
}

struct JniThemeFonts<'e, 'local> {
    env: &'e mut Env<'local>,
    themed: JObject<'local>,
    attributes: StyledAttributes<'local>,
    sample: ShapingSample<'local>,
    constants: TypefaceConstants,
    copied_buffers: CopiedFontBuffers,
}

impl<'e, 'local> JniThemeFonts<'e, 'local> {
    fn new(env: &'e mut Env<'local>, context: &JObject<'_>) -> Result<Self, ThemeFontFailure> {
        let theme = static_int_of(env, STYLES, jni_str!("Theme_DeviceDefault"))?;
        let themed = env.new_object(
            CONTEXT_THEME_WRAPPER,
            jni_sig!("(Landroid/content/Context;I)V"),
            &[JValue::Object(context), JValue::Int(theme)],
        )?;
        Ok(Self {
            themed,
            attributes: StyledAttributes::new(env)?,
            sample: ShapingSample::new(env)?,
            constants: TypefaceConstants::read(env)?,
            copied_buffers: CopiedFontBuffers::default(),
            env,
        })
    }
}

impl ThemeFontProbe for JniThemeFonts<'_, '_> {
    type Failure = ThemeFontFailure;

    fn appearance_font(
        &mut self,
        appearance: TextAppearance,
    ) -> Result<Option<AppearanceFont>, ThemeFontFailure> {
        let Self {
            env,
            themed,
            attributes,
            constants,
            ..
        } = self;
        let read = env.with_local_frame(REFERENCES_PER_APPEARANCE, |env| {
            read_appearance_font(env, themed, attributes, *constants, appearance)
        });
        read.inspect_err(|_| clear_exception(self.env))
    }

    fn drawn_faces(
        &mut self,
        family: &str,
        styles: &[ProbeStyle],
    ) -> Result<Vec<DrawnStyle>, ThemeFontFailure> {
        let Self {
            env,
            sample,
            constants,
            copied_buffers,
            ..
        } = self;
        let read = env.with_local_frame(REFERENCES_PER_DRAWN_FAMILY, |env| {
            let name = env.new_string(family)?;
            let base = typeface_named(env, &name, *constants)?;
            (styles.iter())
                .map(|&style| {
                    env.with_local_frame(REFERENCES_PER_SHAPED_SAMPLE, |env| {
                        read_drawn_style(env, &base, style, sample, *constants, copied_buffers)
                    })
                })
                .collect()
        });
        read.inspect_err(|_| clear_exception(self.env))
    }

    fn matched_face(&self, family: &str) -> Option<FaceFile> {
        let family = CString::new(family).ok()?;
        let mut matcher = ndk::font::FontMatcher::new();
        matcher.set_style(ndk::font::FontWeight::NORMAL, false);
        let units: Vec<u16> = SAMPLE.encode_utf16().collect();
        let font = matcher.match_font(&family, &units, None);
        let index = u32::try_from(font.collection_index()).ok()?;
        let axes = (0..font.axis_count()).map(|axis| AxisSetting {
            axis: AxisTag(font.axis_tag_at(axis).to_be_bytes()),
            value: font.axis_value_at(axis),
        });
        let slope = if font.is_italic() {
            Slope::Italic
        } else {
            Slope::Upright
        };
        let file = FaceData::File(font.path().to_owned());
        Some(face_file(file, index, axes, slope))
    }
}

fn style_name(appearance: TextAppearance) -> &'static JNIStr {
    match appearance {
        TextAppearance::WindowTitle => jni_str!("TextAppearance_DeviceDefault_WindowTitle"),
        TextAppearance::DialogWindowTitle => {
            jni_str!("TextAppearance_DeviceDefault_DialogWindowTitle")
        }
        TextAppearance::ActionBarTitle => {
            jni_str!("TextAppearance_DeviceDefault_Widget_ActionBar_Title")
        }
        TextAppearance::Plain => jni_str!("TextAppearance_DeviceDefault"),
        TextAppearance::WidgetButton => jni_str!("TextAppearance_DeviceDefault_Widget_Button"),
        TextAppearance::Small => jni_str!("TextAppearance_DeviceDefault_Small"),
    }
}

fn read_appearance_font(
    env: &mut Env<'_>,
    themed: &JObject<'_>,
    attributes: &StyledAttributes<'_>,
    constants: TypefaceConstants,
    appearance: TextAppearance,
) -> Result<Option<AppearanceFont>, ThemeFontFailure> {
    let style = static_int_of(env, STYLES, style_name(appearance))?;
    let typed = env
        .call_method(
            themed,
            jni_str!("obtainStyledAttributes"),
            jni_sig!("(I[I)Landroid/content/res/TypedArray;"),
            &[JValue::Int(style), JValue::Object(&attributes.requested)],
        )?
        .l()?;
    let read = read_typed_font(env, &typed, attributes, constants);
    clear_exception(env);
    let recycled = (env.call_method(&typed, jni_str!("recycle"), jni_sig!("()V"), &[]))
        .and_then(JValueOwned::v);
    let typed_font = read?;
    recycled?;
    let Some(family) = typed_font.family else {
        return Ok(None);
    };
    let name = env.new_string(&family)?;
    let base = typeface_named(env, &name, constants)?;
    let typeface = match typed_font.weight {
        Some(weight) => {
            let italic = typed_font.style & constants.italic != 0;
            typeface_at(env, &base, weight.min(constants.heaviest), italic)?
        }
        None => env
            .call_static_method(
                TYPEFACE,
                jni_str!("create"),
                jni_sig!("(Landroid/graphics/Typeface;I)Landroid/graphics/Typeface;"),
                &[JValue::Object(&base), JValue::Int(typed_font.style)],
            )?
            .l()?,
    };
    let weight = int_of(env, &typeface, jni_str!("getWeight"))?;
    let italic = bool_of(env, &typeface, jni_str!("isItalic"))?;
    Ok(Some(AppearanceFont {
        family,
        weight: FontWeight::try_new(f64::from(weight))
            .map_err(|_outside| ThemeFontFailure::TypefaceWeight(weight))?,
        italic,
    }))
}

struct TypedFont {
    family: Option<String>,
    style: jint,
    weight: Option<jint>,
}

fn read_typed_font(
    env: &mut Env<'_>,
    typed: &JObject<'_>,
    attributes: &StyledAttributes<'_>,
    constants: TypefaceConstants,
) -> jni::errors::Result<TypedFont> {
    let family = env
        .call_method(
            typed,
            jni_str!("getString"),
            jni_sig!("(I)Ljava/lang/String;"),
            &[JValue::Int(attributes.font_family)],
        )?
        .l()?;
    Ok(TypedFont {
        family: string_of(env, family)?,
        style: typed_int_of(env, typed, attributes.text_style)?.unwrap_or(constants.normal),
        weight: typed_int_of(env, typed, attributes.text_font_weight)?,
    })
}

fn typed_int_of(
    env: &mut Env<'_>,
    typed: &JObject<'_>,
    index: jint,
) -> jni::errors::Result<Option<jint>> {
    let present = env
        .call_method(
            typed,
            jni_str!("hasValue"),
            jni_sig!("(I)Z"),
            &[JValue::Int(index)],
        )?
        .z()?;
    if !present {
        return Ok(None);
    }
    let never_returned_for_a_present_value = jint::default();
    env.call_method(
        typed,
        jni_str!("getInt"),
        jni_sig!("(II)I"),
        &[
            JValue::Int(index),
            JValue::Int(never_returned_for_a_present_value),
        ],
    )?
    .i()
    .map(Some)
}

fn typeface_named<'local>(
    env: &mut Env<'local>,
    name: &JString<'_>,
    constants: TypefaceConstants,
) -> jni::errors::Result<JObject<'local>> {
    env.call_static_method(
        TYPEFACE,
        jni_str!("create"),
        jni_sig!("(Ljava/lang/String;I)Landroid/graphics/Typeface;"),
        &[JValue::Object(name), JValue::Int(constants.normal)],
    )?
    .l()
}

fn typeface_at<'local>(
    env: &mut Env<'local>,
    base: &JObject<'_>,
    weight: jint,
    italic: bool,
) -> jni::errors::Result<JObject<'local>> {
    env.call_static_method(
        TYPEFACE,
        jni_str!("create"),
        jni_sig!("(Landroid/graphics/Typeface;IZ)Landroid/graphics/Typeface;"),
        &[
            JValue::Object(base),
            JValue::Int(weight),
            JValue::Bool(italic),
        ],
    )?
    .l()
}

fn read_drawn_style(
    env: &mut Env<'_>,
    base: &JObject<'_>,
    style: ProbeStyle,
    sample: &ShapingSample<'_>,
    constants: TypefaceConstants,
    copied_buffers: &mut CopiedFontBuffers,
) -> Result<DrawnStyle, ThemeFontFailure> {
    let weight = style.weight.get();
    let weight = weight
        .to_i32()
        .ok_or(ThemeFontFailure::ProbeWeight(weight))?;
    let styled = typeface_at(env, base, weight, style.italic)?;
    let _replaced_typeface = env
        .call_method(
            &sample.paint,
            jni_str!("setTypeface"),
            jni_sig!("(Landroid/graphics/Typeface;)Landroid/graphics/Typeface;"),
            &[JValue::Object(&styled)],
        )?
        .l()?;
    let glyphs = shape_sample(env, sample)?;
    if first_glyph_style(env, &glyphs)? == FirstGlyphStyle::Synthesized {
        return Ok(DrawnStyle::Synthesized);
    }
    let font = env
        .call_method(
            &glyphs,
            jni_str!("getFont"),
            jni_sig!("(I)Landroid/graphics/fonts/Font;"),
            &[JValue::Int(0)],
        )?
        .l()?;
    let data = face_data(env, &font, copied_buffers)?;
    let index = int_of(env, &font, jni_str!("getTtcIndex"))?;
    let index =
        u32::try_from(index).map_err(|_negative| ThemeFontFailure::CollectionIndex(index))?;
    let axes = axes_of(env, &font)?;
    let slope = slope_of(env, &font, constants)?;
    Ok(DrawnStyle::Face(face_file(data, index, axes, slope)))
}

fn shape_sample<'local>(
    env: &mut Env<'local>,
    sample: &ShapingSample<'_>,
) -> Result<JObject<'local>, ThemeFontFailure> {
    let arguments = [
        JValue::Object(&sample.text),
        JValue::Int(0),
        JValue::Int(sample.length),
        JValue::Int(0),
        JValue::Int(sample.length),
        JValue::Float(0.0),
        JValue::Float(0.0),
        JValue::Bool(false),
        JValue::Object(&sample.paint),
    ];
    let glyphs = env
        .call_static_method(
            TEXT_RUN_SHAPER,
            jni_str!("shapeTextRun"),
            SHAPE_TEXT_RUN,
            &arguments,
        )?
        .l()?;
    if int_of(env, &glyphs, jni_str!("glyphCount"))? == 0 {
        return Err(ThemeFontFailure::NoGlyph);
    }
    Ok(glyphs)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FirstGlyphStyle {
    FromItsFace,
    Synthesized,
}

fn first_glyph_style(
    env: &mut Env<'_>,
    glyphs: &JObject<'_>,
) -> jni::errors::Result<FirstGlyphStyle> {
    let mut synthesizes = |method: &JNIStr| {
        (env.call_method(glyphs, method, jni_sig!("(I)Z"), &[JValue::Int(0)]))
            .and_then(JValueOwned::z)
    };
    Ok(
        if synthesizes(jni_str!("getFakeBold"))? || synthesizes(jni_str!("getFakeItalic"))? {
            FirstGlyphStyle::Synthesized
        } else {
            FirstGlyphStyle::FromItsFace
        },
    )
}

fn face_data(
    env: &mut Env<'_>,
    font: &JObject<'_>,
    copied_buffers: &mut CopiedFontBuffers,
) -> Result<FaceData, ThemeFontFailure> {
    let file = object_of(env, font, jni_str!("getFile"), jni_sig!("()Ljava/io/File;"))?;
    if !file.is_null() {
        let path = object_of(
            env,
            &file,
            jni_str!("getAbsolutePath"),
            jni_sig!("()Ljava/lang/String;"),
        )?;
        let path = string_of(env, path)?.ok_or(ThemeFontFailure::NoPath)?;
        return Ok(FaceData::File(path.into()));
    }
    copied_buffers.bytes_of(env, font).map(FaceData::Memory)
}

fn copy_buffer(env: &mut Env<'_>, buffer: &JByteBuffer<'_>) -> Result<Vec<u8>, ThemeFontFailure> {
    let reading = object_of(
        env,
        buffer,
        jni_str!("duplicate"),
        jni_sig!("()Ljava/nio/ByteBuffer;"),
    )?;
    let remaining = int_of(env, &reading, jni_str!("remaining"))?;
    let bytes = JByteArray::new(env, usize::try_from(remaining)?)?;
    let _read_buffer = env
        .call_method(
            &reading,
            jni_str!("get"),
            jni_sig!("([B)Ljava/nio/ByteBuffer;"),
            &[JValue::Object(&bytes)],
        )?
        .l()?;
    Ok(env.convert_byte_array(&bytes)?)
}

fn axes_of(env: &mut Env<'_>, font: &JObject<'_>) -> Result<Vec<AxisSetting>, ThemeFontFailure> {
    let axes = object_of(
        env,
        font,
        jni_str!("getAxes"),
        jni_sig!("()[Landroid/graphics/fonts/FontVariationAxis;"),
    )?;
    if axes.is_null() {
        return Ok(Vec::new());
    }
    let axes = env.cast_local::<JObjectArray>(axes)?;
    (0..axes.len(env)?)
        .map(|index| {
            env.with_local_frame(REFERENCES_PER_AXIS, |env| {
                let variation = axes.get_element(env, index)?;
                axis_setting_of(env, &variation)
            })
        })
        .collect()
}

fn axis_setting_of(env: &mut Env<'_>, axis: &JObject<'_>) -> Result<AxisSetting, ThemeFontFailure> {
    let tag = object_of(
        env,
        axis,
        jni_str!("getTag"),
        jni_sig!("()Ljava/lang/String;"),
    )?;
    let tag = string_of(env, tag)?.ok_or(ThemeFontFailure::NoAxisTag)?;
    let bytes = <[u8; 4]>::try_from(tag.as_bytes())
        .map_err(|_not_four_bytes| ThemeFontFailure::AxisTag(tag.clone()))?;
    let value = env
        .call_method(axis, jni_str!("getStyleValue"), jni_sig!("()F"), &[])
        .and_then(JValueOwned::f)?;
    Ok(AxisSetting {
        axis: AxisTag(bytes),
        value,
    })
}

fn slope_of(
    env: &mut Env<'_>,
    font: &JObject<'_>,
    constants: TypefaceConstants,
) -> Result<Slope, ThemeFontFailure> {
    let style = object_of(
        env,
        font,
        jni_str!("getStyle"),
        jni_sig!("()Landroid/graphics/fonts/FontStyle;"),
    )?;
    let slant = int_of(env, &style, jni_str!("getSlant"))?;
    Ok(if slant == constants.slant_italic {
        Slope::Italic
    } else {
        Slope::Upright
    })
}

fn string_of(env: &mut Env<'_>, object: JObject<'_>) -> jni::errors::Result<Option<String>> {
    if object.is_null() {
        return Ok(None);
    }
    env.cast_local::<JString>(object)?
        .try_to_string(env)
        .map(Some)
}

fn clear_exception(env: &Env<'_>) {
    if env.exception_check() {
        env.exception_clear();
    }
}
