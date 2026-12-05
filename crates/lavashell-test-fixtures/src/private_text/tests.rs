// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn the_private_text_holds_the_value_and_masks_each_character()
-> Result<(), PrivateTextEncodingError> {
    let text = private_text("hunter2 ✓", '*')?;
    assert_eq!(text.expose(str::to_owned), "hunter2 ✓");
    assert_eq!(text.masked(), "*********");
    Ok(())
}
