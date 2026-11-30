# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  assets,
}:
let
  inherit (pkgs) lib;
  requirement =
    {
      checkEnvironment ? { },
      installLicenses ? "",
      nativeCheckInputs ? [ ],
    }:
    {
      inherit checkEnvironment installLicenses nativeCheckInputs;
    };
  requirements = lib.mapAttrs (_: requirement) {
    lavashell-draw-vulkan = {
      checkEnvironment = assets.validationEnvironment;
      nativeCheckInputs = [ pkgs.spirv-tools ];
    };
    lavashell-keyboard.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/latinime" ${assets.latinime}/NOTICE
    '';
    lavashell-lucide.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/lucide-static" ${assets.lucide}/LICENSE
    '';
    lavashell-repository-hooks.nativeCheckInputs = [ pkgs.git ];
    lavashell-vulkan.nativeCheckInputs = [ pkgs.spirv-tools ];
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
  checkConfigurationOf =
    configuration: crateNames:
    let
      requirements = requirementsOf crateNames;
      environment = lib.mergeAttrsList (map (requirement: requirement.checkEnvironment) requirements);
    in
    {
      nativeCheckInputs =
        configuration.nativeCheckInputs
        ++ lib.concatMap (requirement: requirement.nativeCheckInputs) requirements;
      preCheck =
        configuration.preCheck
        + lib.concatStrings (
          lib.mapAttrsToList (name: value: "export ${lib.toShellVar name value}\n") environment
        );
    };
}
