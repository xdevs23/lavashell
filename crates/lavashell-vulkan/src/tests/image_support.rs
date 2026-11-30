// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::image_memory::Sharing;
use crate::image_support::check_reported_support;

const EXTENT: vk::Extent2D = vk::Extent2D {
    width: 4,
    height: 4,
};

#[derive(Debug, PartialEq, Eq)]
struct DriverQuery {
    asks_for_handle_type: bool,
    expects_external_properties: bool,
}

fn query_for(sharing: Sharing) -> (Result<(), Error>, Option<DriverQuery>) {
    let mut seen = None;
    let checked = check_reported_support(
        vk::Format::R8G8B8A8_UNORM,
        EXTENT,
        vk::ImageUsageFlags::SAMPLED,
        sharing,
        |info, properties| {
            seen = Some(DriverQuery {
                asks_for_handle_type: !info.p_next.is_null(),
                expects_external_properties: !properties.p_next.is_null(),
            });
            properties.image_format_properties.max_extent = vk::Extent3D {
                width: EXTENT.width,
                height: EXTENT.height,
                depth: 1,
            };
            Ok(())
        },
    );
    (checked, seen)
}

#[test]
fn an_image_that_shares_no_memory_chains_no_external_properties_for_the_driver_to_fill() {
    let (checked, seen) = query_for(Sharing::Private);
    assert!(checked.is_ok());
    assert_eq!(
        seen,
        Some(DriverQuery {
            asks_for_handle_type: false,
            expects_external_properties: false,
        })
    );
}

#[test]
fn a_shared_image_asks_for_the_external_properties_of_its_handle_type_and_is_refused_without_them()
{
    let opaque_fd = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;
    for sharing in [Sharing::Export(opaque_fd), Sharing::Import(opaque_fd)] {
        let (checked, seen) = query_for(sharing);
        assert!(matches!(checked, Err(Error::DeviceCannotShare)));
        assert_eq!(
            seen,
            Some(DriverQuery {
                asks_for_handle_type: true,
                expects_external_properties: true,
            })
        );
    }
}
