// SPDX-License-Identifier: GPL-3.0-only
use crate::PortalError;
use crate::settings::{SettingValue, WatchedNamespace, watch_namespace};
use std::collections::HashMap;
use std::hash::Hash;
use std::str::FromStr;

pub async fn watch_keys<K: FromStr + Copy + Eq + Hash>(
    namespace: &'static str,
    keys: &[K],
    mut read: impl FnMut(K, Option<&SettingValue>),
) -> Result<(), PortalError> {
    let Some(WatchedNamespace {
        values,
        mut changes,
    }) = watch_namespace(namespace).await?
    else {
        return Ok(());
    };
    let present: HashMap<K, &SettingValue> = (values.iter())
        .filter_map(|(key, value)| Some((key.parse::<K>().ok()?, value)))
        .collect();
    for &key in keys {
        read(key, present.get(&key).copied());
    }
    while let Some(change) = changes.next_change().await {
        let change = change?;
        if let Ok(key) = change.key.parse::<K>() {
            read(key, Some(&change.value));
        }
    }
    Ok(())
}
