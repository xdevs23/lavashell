// SPDX-License-Identifier: GPL-3.0-only
use super::{refusal_of, resolve_allowed_modifiers};
use ash::vk;
use lavashell_platform::{ExportedAccess, ExportedSurfaceRefusal, FormatModifier, RenderNodeId};
use lavashell_vulkan::{DRM_FORMAT_MOD_LINEAR, DmaBufError};

const TILED: FormatModifier = FormatModifier(0x0100_0000_0000_0001);
const HOST_NODE: RenderNodeId = RenderNodeId(0xe280);
const OTHER_NODE: RenderNodeId = RenderNodeId(0xe281);

#[test]
fn matching_render_node_preserves_non_linear_modifiers() {
    let allowed = [TILED, FormatModifier::LINEAR];
    let resolved = resolve_allowed_modifiers(
        ExportedAccess::Gpu,
        Some(&allowed),
        Some(HOST_NODE),
        Some(HOST_NODE),
    );
    assert_eq!(resolved, Ok(Some(vec![TILED.0, DRM_FORMAT_MOD_LINEAR])));
}

#[test]
fn mismatched_or_missing_render_node_restricts_gpu_to_linear() {
    let allowed = [TILED, FormatModifier::LINEAR];
    assert_eq!(
        resolve_allowed_modifiers(
            ExportedAccess::Gpu,
            Some(&allowed),
            Some(OTHER_NODE),
            Some(HOST_NODE)
        ),
        Ok(Some(vec![DRM_FORMAT_MOD_LINEAR]))
    );
    assert_eq!(
        resolve_allowed_modifiers(ExportedAccess::Gpu, Some(&allowed), Some(HOST_NODE), None),
        Ok(Some(vec![DRM_FORMAT_MOD_LINEAR]))
    );
    assert_eq!(
        resolve_allowed_modifiers(ExportedAccess::Gpu, Some(&allowed), None, Some(HOST_NODE)),
        Ok(Some(vec![DRM_FORMAT_MOD_LINEAR]))
    );
}

#[test]
fn mismatched_render_node_without_linear_is_refused_as_unsupported_format() {
    let allowed = [TILED];
    assert_eq!(
        resolve_allowed_modifiers(
            ExportedAccess::Gpu,
            Some(&allowed),
            Some(OTHER_NODE),
            Some(HOST_NODE)
        ),
        Err(ExportedSurfaceRefusal::UnsupportedFormat)
    );
}

#[test]
fn cpu_access_always_resolves_to_linear() {
    assert_eq!(
        resolve_allowed_modifiers(
            ExportedAccess::Cpu,
            Some(&[TILED]),
            Some(HOST_NODE),
            Some(HOST_NODE)
        ),
        Ok(Some(vec![DRM_FORMAT_MOD_LINEAR]))
    );
}

#[test]
fn non_format_dma_buf_errors_map_to_unavailable() {
    assert_eq!(
        refusal_of(DmaBufError::EmptyAllocation),
        ExportedSurfaceRefusal::Unavailable
    );
    assert_eq!(
        refusal_of(DmaBufError::MissingDescriptor),
        ExportedSurfaceRefusal::Unavailable
    );
    assert_eq!(
        refusal_of(DmaBufError::QueryModifier(vk::Result::ERROR_DEVICE_LOST)),
        ExportedSurfaceRefusal::Unavailable
    );
    assert_eq!(
        refusal_of(DmaBufError::ExportFd(vk::Result::ERROR_UNKNOWN)),
        ExportedSurfaceRefusal::Unavailable
    );
}
