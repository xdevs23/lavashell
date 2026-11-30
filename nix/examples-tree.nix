# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  root,
  rustPlatform,
  sources,
  assets,
}:
{
  examples = import ./examples.nix {
    inherit
      pkgs
      root
      rustPlatform
      sources
      assets
      ;
  };
}
