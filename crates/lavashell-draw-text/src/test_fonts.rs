// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{DrawError, PixelExtent, WorkingColor, WorkingImage, WorkingPixel};

pub const UNITS_PER_EM: u16 = 1000;
pub const STRIKE_PPEM: u8 = 20;
pub const BITMAP_GLYPH: u16 = 1;
pub const ORIGIN_OFFSET: [i16; 2] = [1, -3];
pub const CBDT_BEARINGS: [i8; 2] = [1, 6];
const BITMAP_CODE_POINT: u8 = b'A';
const ADVANCE: u16 = 600;
const GLYPH_COUNT: u16 = 2;

#[must_use]
pub fn bitmap_character() -> char {
    char::from(BITMAP_CODE_POINT)
}

pub fn four_by_two_bitmap() -> Result<WorkingImage, DrawError> {
    let pixels = (0..8_u8)
        .map(|index| WorkingColor::from_srgb_u8(index * 30, 200 - index * 20, 90, 255))
        .map(WorkingColor::to_premultiplied)
        .collect::<Vec<WorkingPixel>>();
    WorkingImage::from_pixels(PixelExtent::new(4, 2)?, pixels)
}

fn length(bytes: &[u8]) -> u32 {
    u32::try_from(bytes.len()).unwrap_or(u32::MAX)
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/otff
fn font_file(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let table_count = u16::try_from(tables.len()).unwrap_or(u16::MAX);
    let mut offset = 12 + 16 * u32::from(table_count);
    let mut file = [
        0x0001_0000_u32.to_be_bytes().as_slice(),
        &table_count.to_be_bytes(),
        &[0; 6],
    ]
    .concat();
    for (tag, table) in tables {
        file.extend_from_slice(tag);
        file.extend_from_slice(&[0; 4]);
        file.extend_from_slice(&offset.to_be_bytes());
        file.extend_from_slice(&length(table).to_be_bytes());
        offset += length(table).next_multiple_of(4);
    }
    for (_tag, table) in tables {
        file.extend_from_slice(table);
        file.resize(file.len().next_multiple_of(4), 0);
    }
    file
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/head
fn head_table() -> Vec<u8> {
    let mut head = vec![0; 54];
    head[..2].copy_from_slice(&1_u16.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
    head[18..20].copy_from_slice(&UNITS_PER_EM.to_be_bytes());
    head
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/maxp
fn maxp_table() -> Vec<u8> {
    [
        0x0000_5000_u32.to_be_bytes().as_slice(),
        &GLYPH_COUNT.to_be_bytes(),
    ]
    .concat()
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/cmap
fn cmap_table() -> Vec<u8> {
    let code_point = u16::from(BITMAP_CODE_POINT);
    let segments: [(u16, u16); 2] = [
        (code_point, BITMAP_GLYPH.wrapping_sub(code_point)),
        (0xFFFF, 1),
    ];
    let segment_count_twice = 4_u16;
    let search_range = 4_u16;
    let entry_selector = 1_u16;
    let format_4_length = 32_u16;
    let codes = segments.map(|(code, _delta)| code.to_be_bytes()).concat();
    let subtable = [
        4_u16.to_be_bytes().as_slice(),
        &format_4_length.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &segment_count_twice.to_be_bytes(),
        &search_range.to_be_bytes(),
        &entry_selector.to_be_bytes(),
        &0_u16.to_be_bytes(),
        &codes,
        &0_u16.to_be_bytes(),
        &codes,
        &segments.map(|(_code, delta)| delta.to_be_bytes()).concat(),
        &[0; 4],
    ]
    .concat();
    [
        0_u16.to_be_bytes().as_slice(),
        &1_u16.to_be_bytes(),
        &3_u16.to_be_bytes(),
        &1_u16.to_be_bytes(),
        &12_u32.to_be_bytes(),
        &subtable,
    ]
    .concat()
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/hhea
fn hhea_table() -> Vec<u8> {
    let ascender = 800_i16;
    let descender = -200_i16;
    [
        0x0001_0000_u32.to_be_bytes().as_slice(),
        &ascender.to_be_bytes(),
        &descender.to_be_bytes(),
        &0_i16.to_be_bytes(),
        &ADVANCE.to_be_bytes(),
        &[0; 22],
        &GLYPH_COUNT.to_be_bytes(),
    ]
    .concat()
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/hmtx
fn hmtx_table() -> Vec<u8> {
    [ADVANCE.to_be_bytes(), [0; 2]]
        .concat()
        .repeat(usize::from(GLYPH_COUNT))
}

fn font_with(bitmap_tables: Vec<([u8; 4], Vec<u8>)>) -> Vec<u8> {
    let mut tables = vec![
        (*b"cmap", cmap_table()),
        (*b"head", head_table()),
        (*b"hhea", hhea_table()),
        (*b"hmtx", hmtx_table()),
        (*b"maxp", maxp_table()),
    ];
    tables.extend(bitmap_tables);
    tables.sort_by_key(|(tag, _table)| *tag);
    font_file(&tables)
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/sbix
#[must_use]
pub fn sbix_font_file(graphic_type: [u8; 4], image: &[u8]) -> Vec<u8> {
    let [offset_x, offset_y] = ORIGIN_OFFSET;
    let glyph_data = [
        offset_x.to_be_bytes().as_slice(),
        &offset_y.to_be_bytes(),
        &graphic_type,
        image,
    ]
    .concat();
    let strike_header_length: u32 = 4 + 4 * 3;
    let sbix = [
        1_u16.to_be_bytes().as_slice(),
        &1_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &12_u32.to_be_bytes(),
        &u16::from(STRIKE_PPEM).to_be_bytes(),
        &72_u16.to_be_bytes(),
        &strike_header_length.to_be_bytes(),
        &strike_header_length.to_be_bytes(),
        &(strike_header_length + length(&glyph_data)).to_be_bytes(),
        &glyph_data,
    ]
    .concat();
    font_with(vec![(*b"sbix", sbix)])
}

// https://learn.microsoft.com/en-us/typography/opentype/spec/cblc
// https://learn.microsoft.com/en-us/typography/opentype/spec/cbdt
#[must_use]
pub fn cbdt_font_file(bit_depth: u8, image_format: u16, image: &[u8]) -> Vec<u8> {
    let [bearing_x, bearing_y] = CBDT_BEARINGS.map(i8::to_be_bytes);
    let height_width = [2, 4];
    let advance = 5;
    let small_metrics = [height_width.as_slice(), &bearing_x, &bearing_y, &[advance]].concat();
    let png_format = 17;
    let glyph_data = if image_format == png_format {
        [
            small_metrics.as_slice(),
            &length(image).to_be_bytes(),
            image,
        ]
        .concat()
    } else {
        [small_metrics.as_slice(), image].concat()
    };
    let cbdt = [
        3_u16.to_be_bytes().as_slice(),
        &0_u16.to_be_bytes(),
        &glyph_data,
    ]
    .concat();
    let header_and_size_length: u32 = 8 + 48;
    let index_subtable = [
        1_u16.to_be_bytes().as_slice(),
        &image_format.to_be_bytes(),
        &4_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &length(&glyph_data).to_be_bytes(),
    ]
    .concat();
    let index_record = [
        BITMAP_GLYPH.to_be_bytes().as_slice(),
        &BITMAP_GLYPH.to_be_bytes(),
        &8_u32.to_be_bytes(),
    ]
    .concat();
    let cblc = [
        3_u16.to_be_bytes().as_slice(),
        &0_u16.to_be_bytes(),
        &1_u32.to_be_bytes(),
        &header_and_size_length.to_be_bytes(),
        &(length(&index_record) + length(&index_subtable)).to_be_bytes(),
        &1_u32.to_be_bytes(),
        &0_u32.to_be_bytes(),
        &[0; 24],
        &BITMAP_GLYPH.to_be_bytes(),
        &BITMAP_GLYPH.to_be_bytes(),
        &[STRIKE_PPEM, STRIKE_PPEM, bit_depth, 1],
        &index_record,
        &index_subtable,
    ]
    .concat();
    font_with(vec![(*b"CBDT", cbdt), (*b"CBLC", cblc)])
}
