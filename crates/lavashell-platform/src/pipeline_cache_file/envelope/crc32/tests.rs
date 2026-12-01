// SPDX-License-Identifier: GPL-3.0-only
use super::crc32;

#[test]
fn the_checksum_of_the_catalogue_check_input_is_the_catalogue_check_value() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn the_checksum_of_no_bytes_is_zero() {
    assert_eq!(crc32(&[]), 0);
}
