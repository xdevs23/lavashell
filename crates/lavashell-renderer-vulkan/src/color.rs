// SPDX-License-Identifier: GPL-3.0-only
use crate::vulkan::PresentingBackend;
use ash::vk;
use lavashell_core::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct Selection {
    pub format: vk::Format,
    pub color_space: vk::ColorSpaceKHR,
    pub info: OutputInfo,
}

fn color_space(profile: OutputProfile) -> vk::ColorSpaceKHR {
    match profile {
        OutputProfile::Srgb => vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputProfile::DisplayP3 => vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT,
        OutputProfile::Rec2020 => vk::ColorSpaceKHR::BT2020_LINEAR_EXT,
        OutputProfile::Hdr10 => vk::ColorSpaceKHR::HDR10_ST2084_EXT,
        OutputProfile::ScRgb => vk::ColorSpaceKHR::EXTENDED_SRGB_LINEAR_EXT,
    }
}

struct Candidate {
    format: vk::Format,
    precision: Precision,
    color_bits: u8,
    alpha_bits: u8,
    floating_point: bool,
}

impl Candidate {
    const fn unorm(
        format: vk::Format,
        precision: Precision,
        color_bits: u8,
        alpha_bits: u8,
    ) -> Self {
        Self {
            format,
            precision,
            color_bits,
            alpha_bits,
            floating_point: false,
        }
    }
}

const CANDIDATES: [Candidate; 5] = [
    Candidate::unorm(vk::Format::B8G8R8A8_UNORM, Precision::Eight, 8, 8),
    Candidate::unorm(vk::Format::R8G8B8A8_UNORM, Precision::Eight, 8, 8),
    Candidate::unorm(vk::Format::A2B10G10R10_UNORM_PACK32, Precision::Ten, 10, 2),
    Candidate::unorm(vk::Format::A2R10G10B10_UNORM_PACK32, Precision::Ten, 10, 2),
    Candidate {
        format: vk::Format::R16G16B16A16_SFLOAT,
        precision: Precision::Float16,
        color_bits: 16,
        alpha_bits: 16,
        floating_point: true,
    },
];

fn candidates_holding(precision: Precision) -> Vec<&'static Candidate> {
    let bits = |candidate: &&Candidate| candidate.precision.significand_bits();
    let mut holding: Vec<_> = (CANDIDATES.iter())
        .filter(|candidate| bits(candidate) >= precision.significand_bits())
        .collect();
    holding.sort_by_key(bits);
    holding
}

pub(crate) fn select(
    formats: &[vk::SurfaceFormatKHR],
    backend: &PresentingBackend,
    request: OutputRequest,
) -> Option<Selection> {
    let space = color_space(request.profile);
    let offered = |candidate: &&&Candidate| {
        (backend.surface_encoding(vk::SurfaceFormatKHR {
            format: candidate.format,
            color_space: space,
        }))
        .is_some()
            && formats.iter().any(|offered| {
                (offered.format == candidate.format || offered.format == vk::Format::UNDEFINED)
                    && offered.color_space == space
            })
    };
    if let Some(candidate) = candidates_holding(request.precision).iter().find(offered) {
        return Some(Selection {
            format: candidate.format,
            color_space: space,
            info: OutputInfo {
                requested: request,
                profile: request.profile,
                color_bits: candidate.color_bits,
                alpha_bits: candidate.alpha_bits,
                floating_point: candidate.floating_point,
                fallback: false,
            },
        });
    }
    if request != OutputRequest::default() {
        let mut fallback = select(formats, backend, OutputRequest::default())?;
        fallback.info.requested = request;
        fallback.info.fallback = true;
        return Some(fallback);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::VulkanRenderer;
    use crate::test_error::TestError;
    use lavashell_draw::select_backend;
    use lavashell_store::Store;
    use lavashell_vulkan::OfferedDevice;
    use std::sync::Arc;

    fn presenting_backend(gpu: &VulkanRenderer) -> Result<Box<PresentingBackend>, TestError> {
        let mut registered = Store::default();
        lavashell_draw_vulkan::register::register(&mut registered);
        let mut offered = Store::default();
        offered.layer(|layer: &mut OfferedDevice| layer.offer(Arc::clone(gpu.device())));
        Ok(select_backend::<PresentingBackend>(&registered, &offered)?.value)
    }

    fn pair(f: vk::Format, c: vk::ColorSpaceKHR) -> vk::SurfaceFormatKHR {
        vk::SurfaceFormatKHR {
            format: f,
            color_space: c,
        }
    }

    #[test]
    fn selection_never_pairs_an_unadvertised_format_with_a_profile() -> Result<(), TestError> {
        let formats = [
            pair(
                vk::Format::B8G8R8A8_UNORM,
                vk::ColorSpaceKHR::SRGB_NONLINEAR,
            ),
            pair(
                vk::Format::A2B10G10R10_UNORM_PACK32,
                vk::ColorSpaceKHR::HDR10_ST2084_EXT,
            ),
        ];
        let gpu = VulkanRenderer::headless()?;
        let backend = presenting_backend(&gpu)?;
        let hdr = select(
            &formats,
            &*backend,
            OutputRequest::new(OutputProfile::Hdr10, Precision::Ten),
        )
        .ok_or(Error::NoSurfaceFormat)?;
        assert_eq!(hdr.info.color_bits, 10);
        assert!(!hdr.info.fallback);
        let p3 = select(
            &formats,
            &*backend,
            OutputRequest::new(OutputProfile::DisplayP3, Precision::Ten),
        )
        .ok_or(Error::NoSurfaceFormat)?;
        assert!(p3.info.fallback);
        assert_eq!(p3.info.profile, OutputProfile::Srgb);
        assert!(select(&formats[1..], &*backend, OutputRequest::default()).is_none());
        Ok(())
    }

    #[test]
    fn a_twelve_bit_request_falls_back_to_eight_bit_srgb_as_no_sixteen_bit_unorm_output_is_encoded()
    -> Result<(), TestError> {
        let selected = select(
            &[
                pair(
                    vk::Format::R16G16B16A16_UNORM,
                    vk::ColorSpaceKHR::SRGB_NONLINEAR,
                ),
                pair(
                    vk::Format::B8G8R8A8_UNORM,
                    vk::ColorSpaceKHR::SRGB_NONLINEAR,
                ),
            ],
            &*presenting_backend(&VulkanRenderer::headless()?)?,
            OutputRequest::new(OutputProfile::Srgb, Precision::Twelve),
        )
        .ok_or(Error::NoSurfaceFormat)?;
        assert_eq!(selected.format, vk::Format::B8G8R8A8_UNORM);
        assert_eq!(selected.info.color_bits, 8);
        assert!(selected.info.fallback);
        Ok(())
    }

    #[test]
    fn a_request_takes_the_nearest_offered_precision_that_holds_it_before_falling_back()
    -> Result<(), TestError> {
        let formats = [
            pair(
                vk::Format::A2B10G10R10_UNORM_PACK32,
                vk::ColorSpaceKHR::HDR10_ST2084_EXT,
            ),
            pair(
                vk::Format::B8G8R8A8_UNORM,
                vk::ColorSpaceKHR::SRGB_NONLINEAR,
            ),
        ];
        let selected = select(
            &formats,
            &*presenting_backend(&VulkanRenderer::headless()?)?,
            OutputRequest::new(OutputProfile::Hdr10, Precision::Eight),
        )
        .ok_or(Error::NoSurfaceFormat)?;
        assert_eq!(selected.format, vk::Format::A2B10G10R10_UNORM_PACK32);
        assert_eq!(selected.info.color_bits, 10);
        assert!(!selected.info.fallback);
        Ok(())
    }

    #[test]
    fn an_hdr10_request_never_takes_an_offered_eight_bit_pq_format() -> Result<(), TestError> {
        let formats = [
            pair(
                vk::Format::B8G8R8A8_UNORM,
                vk::ColorSpaceKHR::HDR10_ST2084_EXT,
            ),
            pair(
                vk::Format::B8G8R8A8_UNORM,
                vk::ColorSpaceKHR::SRGB_NONLINEAR,
            ),
        ];
        let selected = select(
            &formats,
            &*presenting_backend(&VulkanRenderer::headless()?)?,
            OutputRequest::new(OutputProfile::Hdr10, Precision::Eight),
        )
        .ok_or(Error::NoSurfaceFormat)?;
        assert_eq!(selected.color_space, vk::ColorSpaceKHR::SRGB_NONLINEAR);
        assert!(selected.info.fallback);
        Ok(())
    }
}
