// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{OutputFormat, PixelExtent};

#[derive(Debug, thiserror::Error)]
pub enum PixelBufferError {
    #[error("the pixel buffer contains {actual} pixels, but the extent needs {expected}")]
    Length { expected: usize, actual: usize },
    #[error("the pixel ({x}, {y}) lies outside the buffer of extent {extent}")]
    OutsideBuffer { x: u32, y: u32, extent: PixelExtent },
    #[error("the buffer holds {stored:?} pixels, not the {requested:?} pixels asked for")]
    WrongFormat {
        requested: OutputFormat,
        stored: OutputFormat,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb10A2Pixel([u16; 4]);

impl Rgb10A2Pixel {
    pub(crate) fn new(codes: [u16; 4]) -> Option<Self> {
        let fits = |steps: [u16; 4]| codes.iter().zip(steps).all(|(&code, step)| code <= step);
        (OutputFormat::Rgb10A2Unorm.code_steps())
            .is_some_and(fits)
            .then_some(Self(codes))
    }

    #[must_use]
    pub fn from_packed(packed: u32) -> Self {
        let [low, second, third, high] = packed.to_le_bytes().map(u16::from);
        Self([
            low | (second & 0x3) << 8,
            second >> 2 | (third & 0xF) << 6,
            third >> 4 | (high & 0x3F) << 4,
            high >> 6,
        ])
    }

    #[must_use]
    pub const fn codes(self) -> [u16; 4] {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PixelStorage {
    Rgba8(Vec<[u8; 4]>),
    Rgb10A2(Vec<Rgb10A2Pixel>),
    Rgba16F(Vec<[u16; 4]>),
}

impl PixelStorage {
    fn blank(format: OutputFormat, extent: PixelExtent) -> Self {
        let count = extent.pixel_count();
        match format {
            OutputFormat::Rgba8Unorm => Self::Rgba8(vec![[0; 4]; count]),
            OutputFormat::Rgb10A2Unorm => Self::Rgb10A2(vec![Rgb10A2Pixel::default(); count]),
            OutputFormat::Rgba16Float => Self::Rgba16F(vec![[0; 4]; count]),
        }
    }

    const fn len(&self) -> usize {
        match self {
            Self::Rgba8(pixels) => pixels.len(),
            Self::Rgb10A2(pixels) => pixels.len(),
            Self::Rgba16F(pixels) => pixels.len(),
        }
    }

    const fn format(&self) -> OutputFormat {
        match self {
            Self::Rgba8(_) => OutputFormat::Rgba8Unorm,
            Self::Rgb10A2(_) => OutputFormat::Rgb10A2Unorm,
            Self::Rgba16F(_) => OutputFormat::Rgba16Float,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelBuffer {
    extent: PixelExtent,
    storage: PixelStorage,
}

impl PixelBuffer {
    pub fn new(extent: PixelExtent, storage: PixelStorage) -> Result<Self, PixelBufferError> {
        let (expected, actual) = (extent.pixel_count(), storage.len());
        if expected == actual {
            Ok(Self { extent, storage })
        } else {
            Err(PixelBufferError::Length { expected, actual })
        }
    }

    pub(crate) fn blank(format: OutputFormat, extent: PixelExtent) -> Self {
        Self {
            extent,
            storage: PixelStorage::blank(format, extent),
        }
    }

    #[must_use]
    pub const fn extent(&self) -> PixelExtent {
        self.extent
    }

    #[must_use]
    pub const fn storage(&self) -> &PixelStorage {
        &self.storage
    }

    pub(crate) const fn storage_mut(&mut self) -> &mut PixelStorage {
        &mut self.storage
    }

    fn index(&self, x: u32, y: u32) -> Result<usize, PixelBufferError> {
        let extent = self.extent;
        if x < extent.width() && y < extent.height() {
            Ok(extent.pixel_index(x, y))
        } else {
            Err(PixelBufferError::OutsideBuffer { x, y, extent })
        }
    }

    fn wrong_format(&self, requested: OutputFormat) -> PixelBufferError {
        PixelBufferError::WrongFormat {
            requested,
            stored: self.storage.format(),
        }
    }

    pub fn pixel_rgba8(&self, x: u32, y: u32) -> Result<[u8; 4], PixelBufferError> {
        let index = self.index(x, y)?;
        match &self.storage {
            PixelStorage::Rgba8(pixels) => Ok(pixels[index]),
            PixelStorage::Rgb10A2(_) | PixelStorage::Rgba16F(_) => {
                Err(self.wrong_format(OutputFormat::Rgba8Unorm))
            }
        }
    }

    pub fn pixel_rgb10a2(&self, x: u32, y: u32) -> Result<Rgb10A2Pixel, PixelBufferError> {
        let index = self.index(x, y)?;
        match &self.storage {
            PixelStorage::Rgb10A2(pixels) => Ok(pixels[index]),
            PixelStorage::Rgba8(_) | PixelStorage::Rgba16F(_) => {
                Err(self.wrong_format(OutputFormat::Rgb10A2Unorm))
            }
        }
    }

    pub fn pixel_rgba16f(&self, x: u32, y: u32) -> Result<[u16; 4], PixelBufferError> {
        let index = self.index(x, y)?;
        match &self.storage {
            PixelStorage::Rgba16F(pixels) => Ok(pixels[index]),
            PixelStorage::Rgba8(_) | PixelStorage::Rgb10A2(_) => {
                Err(self.wrong_format(OutputFormat::Rgba16Float))
            }
        }
    }
}
