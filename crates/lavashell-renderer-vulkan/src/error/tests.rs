// SPDX-License-Identifier: GPL-3.0-only
use super::Error;
use ash::vk;
use lavashell_error_chain::next_step::NamesNextStep;

#[test]
fn an_error_of_the_vulkan_renderer_takes_the_next_step_of_the_error_it_wraps() {
    let drawing = lavashell_draw::DrawError::GeometryOverflow;
    let drawing_step = drawing.next_step();
    assert_eq!(Error::DrawFrame(drawing).next_step(), drawing_step);
    let vulkan = lavashell_vulkan::Error::Submit(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY);
    let vulkan_step = vulkan.next_step();
    assert_eq!(Error::SubmitCompletion(vulkan).next_step(), vulkan_step);
    let range =
        lavashell_draw::DrawError::from(lavashell_draw::ScalarError::NotFinite(f64::INFINITY));
    let range_step = range.next_step();
    assert_eq!(Error::HdrMetadataRange(range).next_step(), range_step);
}
