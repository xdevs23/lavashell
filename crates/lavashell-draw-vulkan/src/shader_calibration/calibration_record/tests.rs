// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_enum_values::FlagSet;

fn properties(driver_version: u32) -> vk::PhysicalDeviceProperties {
    vk::PhysicalDeviceProperties {
        vendor_id: 0x1234,
        device_id: 0x5678,
        driver_version,
        pipeline_cache_uuid: [7; vk::UUID_SIZE],
        ..vk::PhysicalDeviceProperties::default()
    }
}

fn measured() -> Result<StoredCalibration, TryFromIntError> {
    let mut costs = CostTable::new(NonZeroU64::try_from(65_536_u64)?);
    for group in MenuGroup::ALL {
        for class in MenuGroup::ALL {
            if group.group().serves(class.group().features()) {
                let nanos = u64::from(group.code()) * 1000 + u64::from(class.code());
                costs.set_drawing(group, class, Duration::from_nanos(nanos));
            }
        }
        if group != MenuGroup::Full {
            costs.set_switching(group, Duration::from_nanos(u64::from(group.code()) * 37));
        }
    }
    Ok(StoredCalibration {
        costs,
        members: MenuGroups::new([MenuGroup::Rects, MenuGroup::Shadows, MenuGroup::Full]),
    })
}

fn encoded(key: &CalibrationKey) -> Result<Vec<u8>, TryFromIntError> {
    let calibration = measured()?;
    StoredCalibration::encode(&calibration.costs, calibration.members, key)
}

#[test]
fn a_calibration_read_back_under_its_own_key_equals_the_one_written() -> Result<(), TryFromIntError>
{
    let key = CalibrationKey::of(&properties(3));
    let calibration = measured()?;
    let record = StoredCalibration::encode(&calibration.costs, calibration.members, &key)?;
    assert_eq!(StoredCalibration::decode(&record, &key), Ok(calibration));
    Ok(())
}

#[test]
fn a_calibration_written_under_another_driver_is_refused() -> Result<(), TryFromIntError> {
    let record = encoded(&CalibrationKey::of(&properties(3)))?;
    let updated_driver = CalibrationKey::of(&properties(4));
    assert_eq!(
        StoredCalibration::decode(&record, &updated_driver),
        Err(CalibrationRecordDefect::MeasuredElsewhere)
    );
    Ok(())
}

#[test]
fn a_cut_or_extended_record_is_refused() -> Result<(), TryFromIntError> {
    let key = CalibrationKey::of(&properties(3));
    let record = encoded(&key)?;
    let cut = &record[..record.len() - 1];
    assert_eq!(
        StoredCalibration::decode(cut, &key),
        Err(CalibrationRecordDefect::Truncated)
    );
    let extended = [record.as_slice(), &[0, 0]].concat();
    assert_eq!(
        StoredCalibration::decode(&extended, &key),
        Err(CalibrationRecordDefect::TrailingBytes { count: 2 })
    );
    Ok(())
}

#[test]
fn a_record_naming_a_menu_group_this_build_lacks_is_refused() -> Result<(), TryFromIntError> {
    let key = CalibrationKey::of(&properties(3));
    let mut record = encoded(&key)?;
    let last = record.len() - 1;
    record[last] = 0;
    assert_eq!(
        StoredCalibration::decode(&record, &key),
        Err(CalibrationRecordDefect::UnknownMenuGroup { code: 0 })
    );
    Ok(())
}

#[test]
fn a_record_leaving_a_served_class_unpriced_is_refused() -> Result<(), TryFromIntError> {
    let key = CalibrationKey::of(&properties(3));
    let StoredCalibration { costs, members } = measured()?;
    let mut unpriced = CostTable::new(costs.probe_pixels());
    for (group, class, time) in costs.drawing() {
        if (group, class) != (MenuGroup::Full, MenuGroup::Full) {
            unpriced.set_drawing(group, class, time);
        }
    }
    for (group, time) in costs.switching() {
        unpriced.set_switching(group, time);
    }
    let record = StoredCalibration::encode(&unpriced, members, &key)?;
    assert_eq!(
        StoredCalibration::decode(&record, &key),
        Err(CalibrationRecordDefect::Unpriced)
    );
    Ok(())
}

#[test]
fn a_record_written_in_another_format_version_is_refused_before_its_fields_are_read()
-> Result<(), TryFromIntError> {
    let key = CalibrationKey::of(&properties(3));
    let record = encoded(&key)?;
    let (version, fields) = record.split_at(size_of::<u32>());
    for other in [0, CALIBRATION_FORMAT_VERSION + 1] {
        assert_ne!(version, other.to_le_bytes());
        let other_format = [other.to_le_bytes().as_slice(), fields].concat();
        assert_eq!(
            StoredCalibration::decode(&other_format, &key),
            Err(CalibrationRecordDefect::OtherFormat { version: other })
        );
        assert_eq!(
            StoredCalibration::decode(&other_format[..size_of::<u32>()], &key),
            Err(CalibrationRecordDefect::OtherFormat { version: other })
        );
    }
    Ok(())
}
