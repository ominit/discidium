{
  perSystem = {
    baseline,
    dictionaryPath,
    gstreamerPath,
    lib,
    pkgs,
    runtimeLibraries,
    ...
  }: let
    crate = baseline.crates.discidium;
    desktopItem = pkgs.makeDesktopItem {
      name = "io.github.ominit.discidium";
      desktopName = "Discidium";
      exec = "discidium";
      icon = "io.github.ominit.discidium";
      categories = ["Network" "InstantMessaging"];
    };
    linuxWrapperArgs = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtimeLibraries} \
      --prefix GST_PLUGIN_PATH_1_0 : ${gstreamerPath} \
      --suffix DICPATH : ${dictionaryPath}
    '';
    discidium =
      pkgs.runCommand "discidium-${crate.version}" {
        nativeBuildInputs = [pkgs.makeBinaryWrapper];
        passthru.unwrapped = crate;
        meta.mainProgram = "discidium";
      } ''
        mkdir -p "$out/bin"
        makeBinaryWrapper ${crate}/bin/discidium "$out/bin/discidium" \
          --set-default SSL_CERT_FILE ${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt ${linuxWrapperArgs}
        install -Dm644 ${../crates/discidium/assets/icon/icon.svg} "$out/share/icons/hicolor/scalable/apps/io.github.ominit.discidium.svg"
        ln -s ${desktopItem}/share/applications "$out/share/applications"
      '';
  in {
    packages = {
      inherit discidium;
      default = discidium;
    };
  };
}
