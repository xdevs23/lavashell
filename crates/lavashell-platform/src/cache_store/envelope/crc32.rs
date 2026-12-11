// SPDX-License-Identifier: GPL-3.0-only

// https://reveng.sourceforge.io/crc-catalogue/all.htm#crc.cat.crc-32-iso-hdlc
const REFLECTED_POLYNOMIAL: u32 = 0xEDB8_8320;

const REMAINDERS_OF_BYTES: [u32; 256] = remainders_of_bytes();

const fn remainders_of_bytes() -> [u32; 256] {
    let mut remainders = [0; 256];
    let mut index = 0;
    let mut byte: u32 = 0;
    while index < remainders.len() {
        let mut remainder = byte;
        let mut bit = 0;
        while bit < 8 {
            remainder = if remainder & 1 == 1 {
                (remainder >> 1) ^ REFLECTED_POLYNOMIAL
            } else {
                remainder >> 1
            };
            bit += 1;
        }
        remainders[index] = remainder;
        index += 1;
        byte += 1;
    }
    remainders
}

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |remainder, &byte| {
        let [lowest, ..] = remainder.to_le_bytes();
        REMAINDERS_OF_BYTES[usize::from(lowest ^ byte)] ^ (remainder >> 8)
    })
}

#[cfg(test)]
mod tests;
