# SPDX-License-Identifier: GPL-3.0-only
{ pkgs }:
{
  hostVariable = "CARGO_TARGET_${pkgs.stdenv.hostPlatform.rust.cargoEnvVarTarget}_RUNNER";
}
