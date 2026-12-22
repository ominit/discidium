{
  perSystem = {
    baseline,
    lib,
    pkgs,
    runtimeLibraries,
    ...
  }: let
    crate = baseline.crates.discidium;
    discidium =
      pkgs.runCommand "discidium-${crate.version}" {
        nativeBuildInputs = [pkgs.makeBinaryWrapper];
        passthru.unwrapped = crate;
        meta.mainProgram = "discidium";
      } ''
        mkdir -p "$out/bin"
        makeBinaryWrapper ${crate}/bin/discidium "$out/bin/discidium" \
          --set-default SSL_CERT_FILE ${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt ${
          lib.optionalString (runtimeLibraries != []) "--prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibraries}"
        }
      '';
  in {
    packages = {
      inherit discidium;
      default = discidium;
    };
  };
}
