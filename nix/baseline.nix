{
  baseline = {
    formatters = {
      json.enable = true;
      just.enable = true;
      yaml.enable = true;
    };
    rust = {
      enable = true;
      dynamicDerivations.enable = true;
      deny.settings = {
        licenses.allow = [
          "0BSD"
          "Apache-2.0"
          "Apache-2.0 WITH LLVM-exception"
          "BSD-2-Clause"
          "BSD-3-Clause"
          "BSL-1.0"
          "CC0-1.0"
          "ISC"
          "MIT"
          "MIT-0"
          "MPL-2.0"
          "Unicode-3.0"
          "Unlicense"
          "Zlib"
        ];
        sources.allow-git = ["https://github.com/anomalyco/rune"];
      };
    };
  };

  perSystem = {
    lib,
    pkgs,
    runtimeLibraries,
    ...
  }: {
    _module.args.runtimeLibraries = lib.optionals pkgs.stdenv.hostPlatform.isLinux (with pkgs; [
      fontconfig
      libx11
      libxcb
      libxcursor
      libxi
      libxkbcommon
      libxrandr
      vulkan-loader
      wayland
    ]);

    baseline.devShell.env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
      LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibraries;
    };

    baseline.rust.crates = {
      discidium.buildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [pkgs.libxkbcommon];
      btls-sys = {
        nativeBuildInputs = [pkgs.git];
        env = {
          CMAKE = lib.getExe pkgs.cmake;
          LIBCLANG_PATH = "${lib.getLib pkgs.libclang}/lib";
        };
        patch = ''
          substituteInPlace deps/boringssl/include/openssl/{err,evp,ssl}.h --replace-fail __FILE__ '"boringssl"'
        '';
      };
      xkbcommon.buildInputs = [pkgs.libxkbcommon];
    };
  };
}
