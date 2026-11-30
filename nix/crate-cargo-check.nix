# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  rustPlatform,
  root,
  sources,
  rustPackageDefaults,
}:
{
  pname,
  crate,
  subcommand,
  arguments,
}:
let
  directory = root + "/crates/${crate}";
in
rustPlatform.buildRustPackage (
  rustPackageDefaults
  // import ./vendored-source.nix (sources.sourceAndCargoDeps directory)
  // {
    inherit pname;
    auditable = false;
    buildPhase = ''
      runHook preBuild
      cargo ${
        pkgs.lib.escapeShellArgs (
          [
            subcommand
            "--offline"
            "-p"
            crate
          ]
          ++ arguments
        )
      }
      runHook postBuild
    '';
    doCheck = false;
    installPhase = ''
      touch "$out"
    '';
    postInstall = "";
    dontFixup = true;
  }
)
