# SPDX-License-Identifier: GPL-3.0-only
let
  types = import ./types.nix;
in
{
  aarch64-linux-android = {
    abi = "arm64-v8a";
    architecture = "aarch64";
    role = types.targetRoles.device;
  };
  x86_64-linux-android = {
    abi = "x86_64";
    architecture = "x86_64";
    role = types.targetRoles.emulator;
  };
}
