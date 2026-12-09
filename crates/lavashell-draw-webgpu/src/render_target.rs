// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{DrawError, PixelExtent};
use lavashell_draw_gpu::RootStart;
pub use lavashell_webgpu::{TargetPixels, WebGpuRenderTarget};

pub(crate) const fn root_start(pixels: TargetPixels) -> RootStart {
    match pixels {
        TargetPixels::Hosted => RootStart::HostPixels,
        TargetPixels::Replaced | TargetPixels::Kept => RootStart::Planned,
    }
}

pub(crate) fn target_extent(target: &WebGpuRenderTarget) -> Result<PixelExtent, DrawError> {
    let size = target.texture().size();
    PixelExtent::new(size.width.get(), size.height.get())
}
