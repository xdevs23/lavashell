// SPDX-License-Identifier: GPL-3.0-only
use lavashell_store::Store;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type BackendPreparation<'a> = Pin<Box<dyn Future<Output = ()> + 'a>>;

pub trait BackendPreparer: Send + Sync {
    fn prepare<'a>(
        &'a self,
        registered: &'a Store,
        offered: &'a mut Store,
    ) -> BackendPreparation<'a>;
}

#[derive(Default)]
struct BackendPreparerLayer {
    preparers: Vec<Arc<dyn BackendPreparer>>,
}

pub fn register_backend_preparer(registered: &mut Store, preparer: Arc<dyn BackendPreparer>) {
    registered.layer(|layer: &mut BackendPreparerLayer| layer.preparers.push(preparer));
}

pub async fn prepare_backends(registered: &Store, offered: &mut Store) {
    let Some(layer) = registered.get::<BackendPreparerLayer>() else {
        return;
    };
    for preparer in &layer.preparers {
        preparer.prepare(registered, offered).await;
    }
}
