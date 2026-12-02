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
    const fn color_channels(self) -> usize {
        match self {
            Self::Gray | Self::GrayAlpha => 1,
            Self::Rgb | Self::Rgba => 3,
        }
    }

    const fn alpha_channels(self) -> usize {
        match self {
            Self::Gray | Self::Rgb => 0,
            Self::GrayAlpha | Self::Rgba => 1,
        }
    }

    const fn channels(self) -> usize {
        self.color_channels() + self.alpha_channels()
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

    fn linear_samples(
        self,
        bytes: &[u8],
        layout: SampleLayout,
        transfer: TransferFunction,
    ) -> Vec<f64> {
        let color_channels = layout.color_channels();
        let channels = (0..layout.channels()).cycle();
        match self {
            Self::Eight => {
                let decoded = transfer.decoded_bytes();
                (bytes.iter().zip(channels))
                    .map(|(&sample, channel)| {
                        if channel < color_channels {
                            decoded[usize::from(sample)]
                        } else {
                            UnitInterval::from_byte(sample).get()
                        }
                    })
                    .collect()
            }
            Self::SixteenBigEndian => (self.unit_samples(bytes).into_iter().zip(channels))
                .map(|(sample, channel)| {
                    if channel < color_channels {
                        transfer.decode(sample)
                    } else {
                        sample
                    }
                })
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
        match &self.color {
            SampleColor::Encoded {
                primaries,
                transfer,
            } => EncodedSamples {
                depth: self.depth,
                layout: self.layout,
                primaries: *primaries,
                transfer: *transfer,
            }
            .decode(extent, &self.bytes),
            SampleColor::Profile(profile) => {
                let samples = self.depth.unit_samples(&self.bytes);
                let linear = convert_through_profile(profile, self.layout, &samples)?;
                let pixels = (linear.as_chunks().0.iter()).map(linear_pixel).collect();
                working_image(extent, pixels)
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct EncodedSamples {
    pub depth: SampleDepth,
    pub layout: SampleLayout,
    pub primaries: ColorPrimaries,
    pub transfer: TransferFunction,
}

impl EncodedSamples {
    pub const SRGB_RGBA_BYTES: Self = Self {
        depth: SampleDepth::Eight,
        layout: SampleLayout::Rgba,
        primaries: ColorPrimaries::Srgb,
        transfer: TransferFunction::Srgb,
    };

    pub fn decode(self, extent: PixelExtent, bytes: &[u8]) -> Result<WorkingImage, ImageFileError> {
        let linear = (self.depth).linear_samples(bytes, self.layout, self.transfer);
        let pixels = linear_pixels(self.primaries, self.layout.straight_rgba(&linear));
        working_image(extent, pixels)
    }
}

fn linear_pixels(
    primaries: ColorPrimaries,
    linear_straight_rgba: impl IntoIterator<Item = [f64; 4]>,
) -> Result<Vec<WorkingPixel>, DrawError> {
    let to_working = primaries.to_primaries(ColorPrimaries::Rec2020);
    (linear_straight_rgba.into_iter())
        .map(|[red, green, blue, alpha]| {
            let [red, green, blue] = to_working.mul_vec([red, green, blue]);
            linear_pixel(&[red, green, blue, alpha])
        })
        .collect()
}

fn working_image(
    extent: PixelExtent,
    pixels: Result<Vec<WorkingPixel>, DrawError>,
) -> Result<WorkingImage, ImageFileError> {
    let pixels = pixels.map_err(|source| ImageFileError::WorkingColor { source })?;
    WorkingImage::from_pixels(extent, pixels)
        .map_err(|source| ImageFileError::DecodedSampleCount { source })
}

pub(crate) fn srgb_working_image(
    extent: PixelExtent,
    straight_rgba: impl IntoIterator<Item = [f64; 4]>,
) -> Result<WorkingImage, ImageFileError> {
    let linear = (straight_rgba.into_iter()).map(|[red, green, blue, alpha]| {
        let [red, green, blue] =
            [red, green, blue].map(|channel| TransferFunction::Srgb.decode(channel));
        [red, green, blue, alpha]
    });
    working_image(extent, linear_pixels(ColorPrimaries::Srgb, linear))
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
