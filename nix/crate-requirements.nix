# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  skia,
  assets,
}:
let
  inherit (pkgs) lib;
  requirement =
    {
      buildInputs ? [ ],
      checkEnvironment ? { },
      installLicenses ? "",
      nativeCheckInputs ? [ ],
    }:
    {
      inherit
        buildInputs
        checkEnvironment
        installLicenses
        nativeCheckInputs
        ;
    };
  requirements = lib.mapAttrs (_: requirement) {
    lavashell-draw-vulkan.checkEnvironment = assets.validationEnvironment;
    lavashell-keyboard.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/latinime" ${assets.latinime}/NOTICE
    '';
    lavashell-lucide.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/lucide-static" ${assets.lucide}/LICENSE
    '';
    lavashell-renderer = {
      buildInputs = [ skia ];
      installLicenses = skia.installLicenses ''"$out/share/licenses/skia"'';
    };
    lavashell-repository-hooks.nativeCheckInputs = [ pkgs.git ];
    lavashell-wayland.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/hyprland-protocols" ${pkgs.hyprland-protocols.src}/LICENSE \
        ${pkgs.hyprland-protocols}/share/hyprland-protocols/protocols/hyprland-focus-grab-v1.xml
    '';
  };
  requirementsOf =
    crateNames: lib.attrValues (lib.filterAttrs (name: _: builtins.elem name crateNames) requirements);
in
{
  inherit requirementsOf;
  buildInputsOf =
    crateNames: lib.concatMap (requirement: requirement.buildInputs) (requirementsOf crateNames);
  checkEnvironmentOf =
    crateNames:
    lib.mergeAttrsList (map (requirement: requirement.checkEnvironment) (requirementsOf crateNames));
}
