// SPDX-License-Identifier: GPL-3.0-only
use lavashell_platform::SurfaceControl;
use std::convert::Infallible;

pub struct NoControl;

impl SurfaceControl for NoControl {
    type Error = Infallible;
    type Message = ();

    fn receive(&mut self, (): ()) {}
}
