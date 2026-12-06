# SPDX-License-Identifier: GPL-3.0-only
{
  pkgs,
  assets,
}:
let
  inherit (pkgs) lib;
  types = import ./types.nix;
  gpuTestDeferral = import ./gpu-test-deferral.nix { inherit pkgs; };
  testHostEnvironments = {
    ${types.testHosts.sandbox} = { };
    ${types.testHosts.gpu} = assets.validationEnvironment;
  };
  requirement =
    {
      checkEnvironment ? { },
      installLicenses ? "",
      nativeCheckInputs ? [ ],
      testHost ? types.testHosts.sandbox,
    }:
    {
      inherit
        installLicenses
        nativeCheckInputs
        testHost
        ;
      checkEnvironment = testHostEnvironments.${testHost} // checkEnvironment;
    };
  requirements = lib.mapAttrs (_: requirement) {
    lavashell-bevy.testHost = types.testHosts.gpu;
    lavashell-draw-vulkan = {
      nativeCheckInputs = [ pkgs.spirv-tools ];
      testHost = types.testHosts.gpu;
    };
    lavashell-keyboard.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/latinime" ${assets.latinime}/NOTICE
    '';
    lavashell-lucide.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/lucide-static" ${assets.lucide}/LICENSE
    '';
    lavashell-renderer-vulkan.testHost = types.testHosts.gpu;
    lavashell-repository-hooks.nativeCheckInputs = [ pkgs.git ];
    lavashell-test-vulkan.testHost = types.testHosts.gpu;
    lavashell-test-vulkan-readback.testHost = types.testHosts.gpu;
    lavashell-vulkan = {
      nativeCheckInputs = [ pkgs.spirv-tools ];
      testHost = types.testHosts.gpu;
    };
    lavashell-wayland.installLicenses = ''
      install -Dm444 -t "$out/share/licenses/hyprland-protocols" ${pkgs.hyprland-protocols.src}/LICENSE \
        ${pkgs.hyprland-protocols}/share/hyprland-protocols/protocols/hyprland-focus-grab-v1.xml
    '';
  };
  requirementOf = crateName: requirements.${crateName} or (requirement { });
  requirementsOf =
    crateNames: lib.attrValues (lib.filterAttrs (name: _: builtins.elem name crateNames) requirements);
  testedOn = host: lib.filter (crateName: (requirementOf crateName).testHost == host);
  testedOnGpu = testedOn types.testHosts.gpu;
  exportsOf =
    environment:
    lib.concatStrings (
      lib.mapAttrsToList (name: value: "export ${lib.toShellVar name value}\n") environment
    );
in
{
  inherit requirementOf requirementsOf testedOnGpu;
  checkConfigurationOf =
    configuration: crateNames:
    let
      requirements = requirementsOf (testedOn types.testHosts.sandbox crateNames);
      environment = lib.mergeAttrsList (map (requirement: requirement.checkEnvironment) requirements);
    in
    {
      nativeCheckInputs =
        configuration.nativeCheckInputs
        ++ lib.concatMap (requirement: requirement.nativeCheckInputs) requirements;
      preCheck =
        configuration.preCheck + exportsOf environment + gpuTestDeferral.preCheck (testedOnGpu crateNames);
    };
}
