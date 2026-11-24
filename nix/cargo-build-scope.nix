# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  rustcTarget ? pkgs.stdenv.hostPlatform.rust.rustcTarget,
}:
let
  host = ''--offline --frozen --profile "$cargoBuildType"'';
in
{
  inherit host;
  target = "${host} --target ${rustcTarget}";
}
