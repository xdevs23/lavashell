// SPDX-License-Identifier: GPL-3.0-only
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;
use zbus::{Connection, connection::Builder};

// https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html
const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Settings";

pub struct TestSettingChange {
    pub namespace: &'static str,
    pub key: &'static str,
    pub value: OwnedValue,
}

pub struct TestSettingsPortal {
    pub read_all_reply: zbus::fdo::Result<HashMap<String, HashMap<String, OwnedValue>>>,
    pub changed_before_reply: Vec<TestSettingChange>,
}

#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl TestSettingsPortal {
    async fn read_all(
        &mut self,
        namespaces: Vec<String>,
        #[zbus(connection)] connection: &Connection,
    ) -> zbus::fdo::Result<HashMap<String, HashMap<String, OwnedValue>>> {
        for change in std::mem::take(&mut self.changed_before_reply) {
            emit_setting_changed(connection, &change).await?;
        }
        let reply = self
            .read_all_reply
            .as_mut()
            .map_err(|error| error.clone())?;
        Ok((namespaces.iter())
            .filter_map(|namespace| reply.remove_entry(namespace))
            .collect())
    }
}

impl TestSettingsPortal {
    pub async fn serve(self) -> zbus::Result<Connection> {
        Builder::session()?
            .name(DESTINATION)?
            .serve_at(PATH, self)?
            .build()
            .await
    }
}

pub async fn emit_setting_changed(
    connection: &Connection,
    change: &TestSettingChange,
) -> zbus::Result<()> {
    connection
        .emit_signal(
            None::<&str>,
            PATH,
            INTERFACE,
            "SettingChanged",
            &(change.namespace, change.key, &change.value),
        )
        .await
}
