# SPDX-License-Identifier: GPL-3.0-only
{ pkgs }:
let
  inherit (pkgs) lib;
  softwareRasterizerManifest = "lvp_icd.${pkgs.stdenv.hostPlatform.parsed.cpu.name}.json";
  driverChoices = [
    "VK_DRIVER_FILES"
    "VK_ICD_FILENAMES"
    "VK_ADD_DRIVER_FILES"
    "VK_LOADER_DRIVERS_SELECT"
  ];
  unchosen = variable: "[ -z \"\${${variable}-}\" ]";
  selectionScript = ''
    if ${lib.concatMapStringsSep " && " unchosen driverChoices}; then
      export VK_LOADER_DRIVERS_DISABLE="''${VK_LOADER_DRIVERS_DISABLE:+$VK_LOADER_DRIVERS_DISABLE,}${softwareRasterizerManifest}"
    fi
  '';
  launcherScript = selectionScript + ''
    exec "$@"
  '';
in
{
  inherit selectionScript launcherScript;
  launcher = pkgs.writeShellApplication {
    name = "lavashell-hardware-vulkan-drivers";
    text = launcherScript;
  };
}
