// SPDX-License-Identifier: GPL-3.0-only

use super::{ListLengthOutsideBounds, NonEmptyList};
use crate::wire_format::{WireDecodeError, decode};

type AtMostThree = NonEmptyList<u8, 3>;

fn encoded_list(claimed_length: u32, items: &[u8]) -> Result<Vec<u8>, postcard::Error> {
    let mut bytes = postcard::to_allocvec(&claimed_length)?;
    bytes.extend(items);
    Ok(bytes)
}

fn decoded(bytes: &[u8]) -> Result<AtMostThree, WireDecodeError> {
    decode(bytes).map(|(list, _trailing)| list)
}

#[test]
fn a_list_of_one_up_to_the_most_items_is_built_and_decoded() -> Result<(), postcard::Error> {
    for (length, items) in [(1, vec![7]), (2, vec![7, 8]), (3, vec![7, 8, 9])] {
        let built = AtMostThree::try_new(items.clone());
        assert_eq!(
            built.as_ref().map(NonEmptyList::as_slice),
            Ok(items.as_slice())
        );
        let read = decoded(&encoded_list(length, &items)?);
        assert_eq!(read.ok(), built.ok());
    }
    Ok(())
}

#[test]
fn an_empty_list_or_one_longer_than_the_most_fails_to_build_and_to_decode()
-> Result<(), postcard::Error> {
    assert_eq!(
        AtMostThree::try_new(Vec::new()),
        Err(ListLengthOutsideBounds::Empty)
    );
    assert_eq!(
        AtMostThree::try_new(vec![1, 2, 3, 4]),
        Err(ListLengthOutsideBounds::LongerThan { most: 3 })
    );
    for (length, items) in [(0, Vec::new()), (4, vec![1, 2, 3, 4])] {
        assert!(matches!(
            decoded(&encoded_list(length, &items)?),
            Err(WireDecodeError::Decode(postcard::Error::SerdeDeCustom))
        ));
    }
    Ok(())
}

#[test]
fn decoding_stops_at_the_first_item_past_the_most_whatever_length_the_list_claims()
-> Result<(), postcard::Error> {
    let claimed_far_more = encoded_list(u32::MAX, &[1, 2, 3, 4])?;
    assert!(matches!(
        decoded(&claimed_far_more),
        Err(WireDecodeError::Decode(postcard::Error::SerdeDeCustom))
    ));
    let carried_too_few = encoded_list(u32::MAX, &[1, 2, 3])?;
    assert!(matches!(
        decoded(&carried_too_few),
        Err(WireDecodeError::Decode(
            postcard::Error::DeserializeUnexpectedEnd
        ))
    ));
    Ok(())
}
