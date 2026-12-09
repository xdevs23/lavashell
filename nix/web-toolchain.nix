# SPDX-License-Identifier: GPL-3.0-only
{ rustToolchain }:
let
  target = "wasm32-unknown-unknown";
in
{
  inherit target;
  inherit (rustToolchain { targets = [ target ]; })
    rust
    rustPlatform
    ;
}
