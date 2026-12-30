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
        advisories.ignore = [
          {
            id = "RUSTSEC-2026-0387";
            reason = "Only gleam-core's age dependency still uses p256 0.13. Discidium compiles Gleam plugins without calling Gleam's encryption helpers.";
          }
          {
            id = "RUSTSEC-2026-0620";
            reason = "Only gleam-core's age dependency still uses curve25519-dalek 4. Discidium compiles Gleam plugins without calling Gleam's encryption helpers.";
          }
        ];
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
          "OFL-1.1"
          "Unicode-3.0"
          "Unlicense"
          "Zlib"
        ];
        sources.allow-git = [
          "https://github.com/0x676e67/btls"
          "https://github.com/0x676e67/http2"
          "https://github.com/0x676e67/netty"
          "https://github.com/0x676e67/wreq"
          "https://github.com/0x676e67/wreq-util"
          "https://github.com/anomalyco/rune"
          "https://github.com/gleam-lang/gleam"
          "https://github.com/ominit/baseline"
        ];
      };
    };
  };

  perSystem = {
    dictionaryPath,
    gstreamerPath,
    lib,
    pkgs,
    runtimeLibraries,
    ...
  }: {
    _module.args.runtimeLibraries = lib.optionals pkgs.stdenv.hostPlatform.isLinux (with pkgs; [
      alsa-lib
      fontconfig
      gst_all_1.gstreamer
      gst_all_1.gst-plugins-base
      libopus
      libpulseaudio
      pipewire
      libx11
      libxcb
      libxcursor
      libxi
      libxkbcommon
      libxrandr
      vulkan-loader
      wayland
    ]);

    _module.args.gstreamerPath = lib.makeSearchPathOutput "lib" "lib/gstreamer-1.0" [
      pkgs.gst_all_1.gstreamer
      pkgs.gst_all_1.gst-plugins-base
      pkgs.gst_all_1.gst-plugins-good
      pkgs.pipewire
    ];

    _module.args.dictionaryPath = lib.makeSearchPath "share/hunspell" [
      pkgs.hunspellDicts.en_US
      pkgs.hunspellDicts.en_GB-ise
    ];

    baseline.devShell.env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
      DICPATH = dictionaryPath;
      GST_PLUGIN_PATH_1_0 = gstreamerPath;
      LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibraries;
    };

    baseline.rust.tests.discidium-perf.perf = true;

    baseline.rust.crates = let
      pipewireInputs = {
        nativeBuildInputs = [pkgs.pkg-config pkgs.rustPlatform.bindgenHook];
        buildInputs = [pkgs.pipewire];
      };
    in {
      libspa = pipewireInputs;
      libspa-sys = pipewireInputs;
      pipewire-sys = pipewireInputs;
      alsa-sys = {
        nativeBuildInputs = [pkgs.pkg-config];
        buildInputs = [pkgs.alsa-lib];
      };
      discidium.buildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [
        pkgs.alsa-lib
        pkgs.libxkbcommon
      ];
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
      opusic-sys.env.CMAKE = lib.getExe pkgs.cmake;
    };
  };
}
