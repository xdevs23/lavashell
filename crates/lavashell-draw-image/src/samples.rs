// SPDX-License-Identifier: GPL-3.0-only
use crate::encoded::ImageSize;
use crate::error::ImageFileError;
use lavashell_draw::{
    ColorPrimaries, DrawError, LinearRec2020, PixelExtent, TransferFunction, UnitInterval,
    WorkingColor, WorkingImage, WorkingPixel,
};
use moxcms::{
    CicpColorPrimaries, CicpProfile, ColorProfile, Layout, MatrixCoefficients,
    TransferCharacteristics, TransformOptions,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SampleLayout {
    Gray,
    GrayAlpha,
    Rgb,
    Rgba,
}

impl SampleLayout {
    const fn channels(self) -> usize {
        match self {
            Self::Gray => 1,
            Self::GrayAlpha => 2,
            Self::Rgb => 3,
            Self::Rgba => 4,
        }
    }

    const fn profile_layout(self) -> Layout {
        match self {
            Self::Gray => Layout::Gray,
            Self::GrayAlpha => Layout::GrayAlpha,
            Self::Rgb => Layout::Rgb,
            Self::Rgba => Layout::Rgba,
        }
    }

    fn straight_rgba(self, samples: &[f64]) -> Vec<[f64; 4]> {
        match self {
            Self::Gray => (samples.as_chunks().0.iter())
                .map(|&[gray]| [gray, gray, gray, 1.0])
                .collect(),
            Self::GrayAlpha => (samples.as_chunks().0.iter())
                .map(|&[gray, alpha]| [gray, gray, gray, alpha])
                .collect(),
            Self::Rgb => (samples.as_chunks().0.iter())
                .map(|&[red, green, blue]| [red, green, blue, 1.0])
                .collect(),
            Self::Rgba => samples.as_chunks().0.to_vec(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SampleDepth {
    Eight,
    SixteenBigEndian,
}

impl SampleDepth {
    fn unit_samples(self, bytes: &[u8]) -> Vec<f64> {
        match self {
            Self::Eight => bytes
                .iter()
                .map(|&sample| UnitInterval::from_byte(sample).get())
                .collect(),
            Self::SixteenBigEndian => (bytes.as_chunks().0.iter())
                .map(|&pair| f64::from(u16::from_be_bytes(pair)) / f64::from(u16::MAX))
                .collect(),
        }
    }
}

pub(crate) enum SampleColor {
    Encoded {
        primaries: ColorPrimaries,
        transfer: TransferFunction,
    },
    Profile(Box<ColorProfile>),
}

impl SampleColor {
    pub const SRGB: Self = Self::Encoded {
        primaries: ColorPrimaries::Srgb,
        transfer: TransferFunction::Srgb,
    };

    pub fn embedded(profile: &[u8]) -> Result<Self, ImageFileError> {
        ColorProfile::new_from_slice(profile)
            .map(|profile| Self::Profile(Box::new(profile)))
            .map_err(|source| ImageFileError::ReadProfile { source })
    }
}

pub(crate) struct DecodedSamples {
    pub size: ImageSize,
    pub layout: SampleLayout,
    pub depth: SampleDepth,
    pub bytes: Vec<u8>,
    pub color: SampleColor,
}

impl DecodedSamples {
    pub fn into_working(self) -> Result<WorkingImage, ImageFileError> {
        let extent = PixelExtent::new(self.size.width, self.size.height)
            .map_err(|source| ImageFileError::Extent { source })?;
        let samples = self.depth.unit_samples(&self.bytes);
        let pixels = match &self.color {
            SampleColor::Encoded {
                primaries,
                transfer,
            } => encoded_pixels(*primaries, *transfer, self.layout.straight_rgba(&samples)),
            SampleColor::Profile(profile) => {
                let linear = convert_through_profile(profile, self.layout, &samples)?;
                (linear.as_chunks().0.iter()).map(linear_pixel).collect()
            }
        }
        .map_err(|source| ImageFileError::WorkingColor { source })?;
        WorkingImage::from_pixels(extent, pixels)
            .map_err(|source| ImageFileError::DecodedSampleCount { source })
    }
}

fn encoded_pixels(
    primaries: ColorPrimaries,
    transfer: TransferFunction,
    straight_rgba: impl IntoIterator<Item = [f64; 4]>,
) -> Result<Vec<WorkingPixel>, DrawError> {
    let to_working = primaries.to_primaries(ColorPrimaries::Rec2020);
    (straight_rgba.into_iter())
        .map(|[red, green, blue, alpha]| {
            let decoded = [red, green, blue].map(|channel| transfer.decode(channel));
            let [red, green, blue] = to_working.mul_vec(decoded);
            linear_pixel(&[red, green, blue, alpha])
        })
        .collect()
}

pub(crate) fn srgb_working_image(
    extent: PixelExtent,
    straight_rgba: impl IntoIterator<Item = [f64; 4]>,
) -> Result<WorkingImage, ImageFileError> {
    let pixels = encoded_pixels(ColorPrimaries::Srgb, TransferFunction::Srgb, straight_rgba)
        .map_err(|source| ImageFileError::WorkingColor { source })?;
    WorkingImage::from_pixels(extent, pixels)
        .map_err(|source| ImageFileError::DecodedSampleCount { source })
}

pub(crate) fn straight_of_premultiplied([red, green, blue, alpha]: [u8; 4]) -> [f64; 4] {
    let straight = |premultiplied: u8| f64::from(premultiplied) / f64::from(alpha.max(1));
    [
        straight(red),
        straight(green),
        straight(blue),
        UnitInterval::from_byte(alpha).get(),
    ]
}

fn linear_pixel(&[red, green, blue, alpha]: &[f64; 4]) -> Result<WorkingPixel, DrawError> {
    let rgb = LinearRec2020::new(red, green, blue)?;
    Ok(WorkingColor::new(rgb, UnitInterval::new(alpha)?).to_premultiplied())
}

fn linear_rec2020() -> ColorProfile {
    ColorProfile::new_from_cicp(CicpProfile {
        color_primaries: CicpColorPrimaries::Bt2020,
        transfer_characteristics: TransferCharacteristics::Linear,
        matrix_coefficients: MatrixCoefficients::Identity,
        full_range: true,
    })
}

fn convert_through_profile(
    source: &ColorProfile,
    layout: SampleLayout,
    samples: &[f64],
) -> Result<Vec<f64>, ImageFileError> {
    let conversion = source
        .create_transform_f64(
            layout.profile_layout(),
            &linear_rec2020(),
            Layout::Rgba,
            TransformOptions {
                allow_extended_range_rgb_xyz: true,
                ..TransformOptions::default()
            },
        )
        .map_err(|source| ImageFileError::ConvertProfile { source })?;
    let mut linear = vec![0.0; samples.len() / layout.channels() * 4];
    conversion
        .transform(samples, &mut linear)
        .map_err(|source| ImageFileError::ConvertProfile { source })?;
    Ok(linear)
}
