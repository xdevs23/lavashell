# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  rustPlatform,
  root,
  cargoWorkspace,
}:
let
  workspace = cargoWorkspace.directory;
  clippy = import ./cargo-clippy.nix { inherit pkgs; };
  artifactRecord = import ./cargo-artifact-record.nix { inherit pkgs; };
  package =
    attributes:
    rustPlatform.buildRustPackage (
      {
        version = (pkgs.lib.importTOML (root + "/${workspace}/Cargo.toml")).workspace.package.version;
        inherit (cargoWorkspace) cargoDeps;
        meta.license = pkgs.lib.licenses.gpl3Only;
      }
      // attributes
    );
in
{
  inherit package;
  check =
    {
      nativeBuildInputs ? [ ],
      ...
    }@attributes:
    package (
      clippy [ "--workspace" ]
      // {
        cargoRoot = workspace;
        buildAndTestSubdir = workspace;
        dontCargoInstall = true;
        installPhase = ''
          runHook preInstall
          touch "$out"
          runHook postInstall
        '';
      }
      // attributes
      // {
        nativeBuildInputs = artifactRecord.nativeBuildInputs ++ nativeBuildInputs;
      }
    );
}
