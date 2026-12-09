// SPDX-License-Identifier: GPL-3.0-only
use crate::{WebCanvas, WebControl, WebPage};
use lavashell_platform::{RegisteredSurfaceBackend, RegisteredSurfaceRenderer};
use lavashell_renderer::RendererTarget;
use lavashell_store::Store;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type RegisteredWebBackend = RegisteredSurfaceBackend<WebControl, WebCanvas>;

pub type RegisteredWebRenderer = RegisteredSurfaceRenderer<WebControl, WebCanvas>;

pub struct WebDisplay {
    page: WebPage,
    offered: Arc<Store>,
}

impl WebDisplay {
    #[must_use]
    pub fn new(page: WebPage, offered: Arc<Store>) -> Self {
        Self { page, offered }
    }

    #[must_use]
    pub const fn page(&self) -> &WebPage {
        &self.page
    }

    #[must_use]
    pub const fn offered(&self) -> &Arc<Store> {
        &self.offered
    }
}

impl RendererTarget for WebDisplay {
    type Renderer = RegisteredWebBackend;
}

pub type WebPreparation<'a> = Pin<Box<dyn Future<Output = ()> + 'a>>;

pub trait WebPreparer: Send + Sync {
    fn prepare<'a>(
        &'a self,
        page: &'a WebPage,
        registered: &'a Store,
        offered: &'a mut Store,
    ) -> WebPreparation<'a>;
}

#[derive(Default)]
struct WebPreparerLayer {
    preparers: Vec<Arc<dyn WebPreparer>>,
}

pub fn register_web_preparer(registered: &mut Store, preparer: Arc<dyn WebPreparer>) {
    registered.layer(|layer: &mut WebPreparerLayer| layer.preparers.push(preparer));
}

pub async fn prepare_display(page: &WebPage, registered: &Store) -> Store {
    let mut offered = Store::default();
    let Some(layer) = registered.get::<WebPreparerLayer>() else {
        return offered;
    };
    for preparer in &layer.preparers {
        preparer.prepare(page, registered, &mut offered).await;
    }
    offered
}
