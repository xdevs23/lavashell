# SPDX-License-Identifier: GPL-3.0-only
{
  nix,
  pkgs,
  rustPlatform,
  root,
}:
let
  buildInputs = { inherit pkgs rustPlatform root; };
  sourcesAndAssets = import (nix + "/sources-and-assets.nix") buildInputs;
in
sourcesAndAssets // import (nix + "/examples-tree.nix") (sourcesAndAssets // buildInputs)
