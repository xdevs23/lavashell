// SPDX-License-Identifier: GPL-3.0-only
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::convert::Infallible;
use std::hash::Hash;
use std::mem;

#[derive(Debug)]
pub struct FrameCache<Key, Value> {
    this_frame: HashMap<Key, Value>,
    last_frame: HashMap<Key, Value>,
}

impl<Key, Value> Default for FrameCache<Key, Value> {
    fn default() -> Self {
        Self {
            this_frame: HashMap::new(),
            last_frame: HashMap::new(),
        }
    }
}

impl<Key: Eq + Hash, Value> FrameCache<Key, Value> {
    pub fn start_frame(&mut self) {
        self.last_frame = mem::take(&mut self.this_frame);
    }

    pub fn get_or_insert_with(&mut self, key: Key, make: impl FnOnce(&Key) -> Value) -> &mut Value {
        let Ok(value) = self.get_or_try_insert_with(key, |key| Ok::<_, Infallible>(make(key)));
        value
    }

    pub fn get_or_try_insert_with<Error>(
        &mut self,
        key: Key,
        make: impl FnOnce(&Key) -> Result<Value, Error>,
    ) -> Result<&mut Value, Error> {
        Ok(match self.this_frame.entry(key) {
            Entry::Occupied(asked) => asked.into_mut(),
            Entry::Vacant(unasked) => {
                let value = match self.last_frame.remove(unasked.key()) {
                    Some(kept) => kept,
                    None => make(unasked.key())?,
                };
                unasked.insert(value)
            }
        })
    }
}

#[cfg(test)]
mod tests;
