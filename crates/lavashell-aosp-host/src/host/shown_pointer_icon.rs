// SPDX-License-Identifier: GPL-3.0-only
use crate::pointer_icon::SystemPointerIcon;

pub(crate) type PointerIconListener = Box<dyn Fn(SystemPointerIcon) + Send>;

#[derive(Default)]
pub(super) struct ShownPointerIcon {
    icon: Option<SystemPointerIcon>,
    listener: Option<PointerIconListener>,
}

impl ShownPointerIcon {
    pub(super) fn show(&mut self, icon: SystemPointerIcon) {
        if self.icon != Some(icon) {
            self.icon = Some(icon);
            self.deliver();
        }
    }

    pub(super) fn listen(&mut self, listener: PointerIconListener) {
        self.listener = Some(listener);
        self.deliver();
    }

    fn deliver(&self) {
        if let (Some(icon), Some(listener)) = (self.icon, &self.listener) {
            listener(icon);
        }
    }
}
