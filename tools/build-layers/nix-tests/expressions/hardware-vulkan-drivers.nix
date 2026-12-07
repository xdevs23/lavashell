# SPDX-License-Identifier: GPL-3.0-only
{ arguments }:
let
  input = builtins.fromJSON arguments;
  hardwareVulkanDrivers = import (/. + input.nix + "/hardware-vulkan-drivers.nix") {
    pkgs = import input.nixpkgs { };
  };
in
{
  inherit (hardwareVulkanDrivers) launcherScript;
}
