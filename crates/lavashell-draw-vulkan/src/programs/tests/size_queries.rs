// SPDX-License-Identifier: GPL-3.0-only
use super::{EntryPointWordsFailure, entry_point_words, every_program};
use lavashell_test_vulkan::{SizeQuery, size_queries_in};

#[test]
fn no_entry_point_of_any_program_queries_the_length_of_a_buffer()
-> Result<(), EntryPointWordsFailure> {
    for program in every_program()? {
        for compiled in entry_point_words(&program) {
            let (entry, words) = compiled?;
            let queries = size_queries_in(words.words()).map_err(|source| {
                EntryPointWordsFailure::SizeQueries {
                    entry: entry.to_owned(),
                    source,
                }
            })?;
            assert!(!queries.contains(&SizeQuery::BufferLength), "{entry}");
        }
    }
    Ok(())
}
