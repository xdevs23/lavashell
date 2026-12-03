# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  root,
  rustToolchain,
  cargoWorkspace,
}:
let
  inherit
    (rustToolchain {
      targets = [ ];
      extensions = [ "rustc-dev" ];
    })
    rustPlatform
    ;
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
    ;
in
{
  tool = package (
    import ./nested-cargo-workspace.nix { inherit pkgs root cargoWorkspace; }
    // {
      pname = "lavashell-reachability";
      # https://rustc-dev-guide.rust-lang.org/rustc-driver/intro.html
      env.RUSTC_BOOTSTRAP = "1";
      meta = {
        license = pkgs.lib.licenses.gpl3Only;
        mainProgram = "lavashell-reachability";
      };
    }
  );
}
