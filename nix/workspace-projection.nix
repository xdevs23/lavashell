# SPDX-License-Identifier: GPL-3.0-only
{
  lib,
  root,
  projections,
}:
rec {
  workspaceCrates = import ./workspace-crates.nix { inherit lib root; };
  toml = import ./cargo-toml.nix { inherit lib; };
  targets = import ./cargo-targets.nix { inherit lib; };
  packageDirectories = import ./package-directories.nix { inherit lib root; };
  packageTests = import ./package-tests.nix { inherit lib workspaceCrates packageDirectories; };
  projection = import ./projection.nix {
    inherit
      lib
      root
      projections
      toml
      workspaceCrates
      packageTests
      targets
      ;
    lock = import ./cargo-lock.nix { inherit lib root; };
  };
}
