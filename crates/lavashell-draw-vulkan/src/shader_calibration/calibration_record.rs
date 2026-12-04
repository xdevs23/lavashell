// SPDX-License-Identifier: GPL-3.0-only
use super::cost_table::CostTable;
use crate::shader_composer::draw_source;
use crate::shader_groups::{MenuGroup, MenuGroups};
use ash::vk;
use lavashell_enum_values::FlagSet;
use std::num::{NonZeroU64, TryFromIntError};
use std::time::Duration;

// http://www.isthe.com/chongo/tech/comp/fnv/index.html#FNV-param
const FNV_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_64_PRIME: u64 = 0x0000_0100_0000_01b3;

const CALIBRATION_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CalibrationKey {
    vendor_id: u32,
    device_id: u32,
    driver_version: u32,
    pipeline_cache_uuid: [u8; vk::UUID_SIZE],
    shaders: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StoredCalibration {
    pub(crate) costs: CostTable,
    pub(crate) members: MenuGroups,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum CalibrationRecordDefect {
    #[error("the record ends before its last field")]
    Truncated,
    #[error(
        "the record has format version {version}, where this build reads version \
         {CALIBRATION_FORMAT_VERSION}"
    )]
    OtherFormat { version: u32 },
    #[error("the record was measured on another device, driver or shader composition")]
    MeasuredElsewhere,
    #[error("the record names menu group {code}, which this build does not have")]
    UnknownMenuGroup { code: u8 },
    #[error("the record measured its probes over no pixel")]
    NoProbePixels,
    #[error("the record leaves a menu group unpriced on a class it serves")]
    Unpriced,
    #[error("the record holds {count} bytes after its last field")]
    TrailingBytes { count: usize },
}

struct RecordReader<'record> {
    left: &'record [u8],
}

fn fnv_1a(hash: u64, bytes: &[u8]) -> u64 {
    (bytes.iter()).fold(hash, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV_64_PRIME)
    })
}

fn count(entries: usize) -> Result<u8, TryFromIntError> {
    u8::try_from(entries)
}

fn nanos(time: Duration) -> Result<u64, TryFromIntError> {
    u64::try_from(time.as_nanos())
}

impl CalibrationKey {
    pub(crate) fn of(properties: &vk::PhysicalDeviceProperties) -> Self {
        let format = fnv_1a(
            FNV_64_OFFSET_BASIS,
            &CALIBRATION_FORMAT_VERSION.to_le_bytes(),
        );
        let shaders = (MenuGroup::ALL.into_iter()).fold(format, |hash, menu| {
            let coded = fnv_1a(hash, &[menu.code()]);
            fnv_1a(coded, draw_source(menu.group()).as_bytes())
        });
        Self {
            vendor_id: properties.vendor_id,
            device_id: properties.device_id,
            driver_version: properties.driver_version,
            pipeline_cache_uuid: properties.pipeline_cache_uuid,
            shaders,
        }
    }

    fn write_to(&self, record: &mut Vec<u8>) {
        record.extend(self.vendor_id.to_le_bytes());
        record.extend(self.device_id.to_le_bytes());
        record.extend(self.driver_version.to_le_bytes());
        record.extend(self.pipeline_cache_uuid);
        record.extend(self.shaders.to_le_bytes());
    }

    fn read_from(reader: &mut RecordReader<'_>) -> Result<Self, CalibrationRecordDefect> {
        Ok(Self {
            vendor_id: u32::from_le_bytes(reader.bytes()?),
            device_id: u32::from_le_bytes(reader.bytes()?),
            driver_version: u32::from_le_bytes(reader.bytes()?),
            pipeline_cache_uuid: reader.bytes()?,
            shaders: u64::from_le_bytes(reader.bytes()?),
        })
    }
}

impl RecordReader<'_> {
    fn bytes<const LENGTH: usize>(&mut self) -> Result<[u8; LENGTH], CalibrationRecordDefect> {
        let (field, left) =
            (self.left.split_first_chunk::<LENGTH>()).ok_or(CalibrationRecordDefect::Truncated)?;
        self.left = left;
        Ok(*field)
    }

    fn byte(&mut self) -> Result<u8, CalibrationRecordDefect> {
        let [byte] = self.bytes()?;
        Ok(byte)
    }

    fn menu(&mut self) -> Result<MenuGroup, CalibrationRecordDefect> {
        let code = self.byte()?;
        MenuGroup::of_code(code).ok_or(CalibrationRecordDefect::UnknownMenuGroup { code })
    }

    fn time(&mut self) -> Result<Duration, CalibrationRecordDefect> {
        Ok(Duration::from_nanos(u64::from_le_bytes(self.bytes()?)))
    }
}

impl StoredCalibration {
    pub(crate) fn encode(
        costs: &CostTable,
        members: MenuGroups,
        key: &CalibrationKey,
    ) -> Result<Vec<u8>, TryFromIntError> {
        let mut record = CALIBRATION_FORMAT_VERSION.to_le_bytes().to_vec();
        key.write_to(&mut record);
        record.extend(costs.probe_pixels().get().to_le_bytes());
        let drawing: Vec<_> = costs.drawing().collect();
        record.push(count(drawing.len())?);
        for (group, class, time) in drawing {
            record.extend([group.code(), class.code()]);
            record.extend(nanos(time)?.to_le_bytes());
        }
        let switching: Vec<_> = costs.switching().collect();
        record.push(count(switching.len())?);
        for (group, time) in switching {
            record.push(group.code());
            record.extend(nanos(time)?.to_le_bytes());
        }
        record.push(count(members.iter().count())?);
        record.extend(members.iter().map(MenuGroup::code));
        Ok(record)
    }

    pub(crate) fn decode(
        record: &[u8],
        key: &CalibrationKey,
    ) -> Result<Self, CalibrationRecordDefect> {
        let mut reader = RecordReader { left: record };
        let version = u32::from_le_bytes(reader.bytes()?);
        if version != CALIBRATION_FORMAT_VERSION {
            return Err(CalibrationRecordDefect::OtherFormat { version });
        }
        if CalibrationKey::read_from(&mut reader)? != *key {
            return Err(CalibrationRecordDefect::MeasuredElsewhere);
        }
        let probe_pixels = NonZeroU64::new(u64::from_le_bytes(reader.bytes()?))
            .ok_or(CalibrationRecordDefect::NoProbePixels)?;
        let mut costs = CostTable::new(probe_pixels);
        for _ in 0..reader.byte()? {
            let (group, class) = (reader.menu()?, reader.menu()?);
            costs.set_drawing(group, class, reader.time()?);
        }
        for _ in 0..reader.byte()? {
            let group = reader.menu()?;
            costs.set_switching(group, reader.time()?);
        }
        let mut members = MenuGroups::default();
        for _ in 0..reader.byte()? {
            members = members.with(reader.menu()?);
        }
        match reader.left.len() {
            0 if costs.prices_every_served_class() => Ok(Self { costs, members }),
            0 => Err(CalibrationRecordDefect::Unpriced),
            count => Err(CalibrationRecordDefect::TrailingBytes { count }),
        }
    }
}

#[cfg(test)]
mod tests;
