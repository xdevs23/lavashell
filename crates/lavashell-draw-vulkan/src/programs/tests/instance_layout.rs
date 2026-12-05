// SPDX-License-Identifier: GPL-3.0-only
use super::{Program, ShaderGroup, VulkanDrawError};
use crate::error::CountedValue;
use crate::records::InstanceRecord;
use naga::TypeInner;

#[test]
fn the_shader_instance_spans_the_bytes_of_an_instance_record() -> Result<(), VulkanDrawError> {
    let module = Program::parse_draw(ShaderGroup::full())?.module;
    let record_bytes = u32::try_from(size_of::<InstanceRecord>())
        .map_err(VulkanDrawError::range(CountedValue::BufferBytes))?;
    let spans: Vec<_> = (module.types.iter())
        .filter(|(_, declared)| declared.name.as_deref() == Some("Instance"))
        .map(|(_, declared)| match declared.inner {
            TypeInner::Struct { span, .. } => Some(span),
            _ => None,
        })
        .collect();
    assert_eq!(spans, [Some(record_bytes)]);
    Ok(())
}
