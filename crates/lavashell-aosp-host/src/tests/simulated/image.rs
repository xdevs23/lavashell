// SPDX-License-Identifier: GPL-3.0-only

use super::reader::{Buffer, Event, Log, Queue};
use crate::native_api::{BufferDescription, CropRect};
use lavashell_draw::ExternalAlpha;
use std::cell::Cell;
use std::os::fd::OwnedFd;
use std::rc::Rc;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("an invalid parameter")]
    InvalidParameter,
    #[error("an invalid object")]
    InvalidObject,
    #[error("an invalid operation")]
    InvalidOperation,
    #[error("the host cannot make the acquire fence of a simulated image")]
    AcquireFence(#[source] std::io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HardwareBufferFormat(u32);

impl HardwareBufferFormat {
    pub const R8G8B8A8_UNORM: Self = Self(1);
    pub const R8G8B8X8_UNORM: Self = Self(2);
    pub const R16G16B16A16_FLOAT: Self = Self(0x16);
}

pub struct Image {
    buffer: Rc<(Buffer, Log)>,
    queue: Rc<Queue>,
    released: Cell<bool>,
}

impl Image {
    pub fn hardware_buffer(&self) -> Result<HardwareBuffer, MediaError> {
        self.readable()?;
        Ok(HardwareBuffer(self.buffer.clone()))
    }

    pub fn crop_rect(&self) -> Result<CropRect, MediaError> {
        self.readable()?;
        let buffer = &self.buffer.0;
        let (width, height) = buffer.size.signed().ok_or(MediaError::InvalidObject)?;
        let (left, top, right, bottom) = buffer.crop.unwrap_or((0, 0, width, height));
        Ok(CropRect {
            left,
            top,
            right,
            bottom,
        })
    }

    fn readable(&self) -> Result<(), MediaError> {
        if self.queue.deleted.get() {
            return Err(MediaError::InvalidObject);
        }
        Ok(())
    }

    pub(super) fn new(buffer: Rc<(Buffer, Log)>, queue: &Rc<Queue>) -> Self {
        Self {
            buffer,
            queue: queue.clone(),
            released: Cell::new(false),
        }
    }

    pub fn delete_async(self, fence: OwnedFd) {
        assert!(
            !self.queue.deleted.get(),
            "a fence handed to an image of a deleted reader is never closed"
        );
        self.queue.keep(fence);
        self.release(true);
    }

    fn release(&self, fenced: bool) {
        self.released.set(true);
        self.queue.acquired.set(self.queue.acquired.get() - 1);
        let id = self.buffer.0.id;
        self.queue
            .log
            .borrow_mut()
            .push(Event::Released { id, fenced });
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        if !self.released.get() {
            self.release(false);
        }
    }
}

pub struct HardwareBuffer(Rc<(Buffer, Log)>);

impl HardwareBuffer {
    pub fn id(&self) -> std::io::Result<u64> {
        self.0.0.id()
    }

    pub fn describe(&self) -> BufferDescription {
        let buffer = &self.0.0;
        BufferDescription {
            size: buffer.size,
            layers: buffer.layers,
            usage: buffer.usage.clone(),
            alpha: if buffer.format == HardwareBufferFormat::R8G8B8X8_UNORM {
                ExternalAlpha::Undefined
            } else {
                ExternalAlpha::Premultiplied
            },
        }
    }

    pub(super) fn contents(&self) -> (&Buffer, &Log) {
        (&self.0.0, &self.0.1)
    }
}
