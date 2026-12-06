# SPDX-License-Identifier: GPL-3.0-only
{ pkgs }:
let
  inherit (pkgs) lib;
  cargoRunner = import ./cargo-runner.nix { inherit pkgs; };
  suites = "libexec/lavashell-gpu-tests";
  script = crates: ''
    set -euo pipefail
    case "$CARGO_PKG_NAME" in
      ${lib.concatMapStringsSep " | " lib.escapeShellArg crates})
        install -D -m 555 -t "$out/${suites}/$CARGO_PKG_NAME" "$1"
        printf '%s of %s runs outside the sandbox through lavashell-gpu-tests\n' "''${1##*/}" "$CARGO_PKG_NAME"
        ;;
      *)
        exec "$@"
        ;;
    esac
  '';
in
{
  inherit suites script;
  preCheck =
    crates:
    lib.optionalString (crates != [ ]) ''
      export ${cargoRunner.hostVariable}=${pkgs.writeShellScript "lavashell-gpu-test-deferral" (script crates)}
    '';
}
