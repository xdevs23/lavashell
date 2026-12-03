# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  rustPlatform,
  root,
  cargoWorkspace,
}:
let
  nestedWorkspace = import ./nested-cargo-workspace.nix { inherit pkgs root cargoWorkspace; };
  testPackage = "lavashell-nix-tests";
  inherit
    (import ./cargo-workspace-packages.nix {
      inherit
        pkgs
        rustPlatform
        root
        cargoWorkspace
        ;
    })
    package
    check
    ;
in
{
  tools = package (
    nestedWorkspace
    // {
      pname = "lavashell-build-layers";
    }
  );
  nixTests = check {
    pname = testPackage;
    src = root;
    cargoBuildFlags = [
      "--package"
      testPackage
    ];
    cargoTestFlags = [
      "--package"
      testPackage
    ];
    nativeCheckInputs = [ pkgs.nix ];
    env.LAVASHELL_NIXPKGS = "${pkgs.path}";
    preCheck = ''
      export HOME="$TMPDIR" NIX_STORE_DIR="$TMPDIR/store" NIX_STATE_DIR="$TMPDIR/state" NIX_LOG_DIR="$TMPDIR/log"
      nix-store --init
    '';
  };
}
