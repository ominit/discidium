{inputs, ...}: {
  perSystem = {
    lib,
    system,
    pkgs,
    rustToolchain,
    withMold,
    runtimeLibraries,
    ...
  }: {
    devShells.default =
      (pkgs.mkShell.override {
        stdenv = withMold pkgs.clangStdenv;
      }) {
        buildInputs = with pkgs;
          [
            cargo-edit
            cargo-msrv
            cargo-watch
            cargo-deny
            cargo-nextest
            cargo-autoinherit
            inputs.crate2nix.packages.${system}.default
            rustToolchain
            rust-analyzer

            just
            pkg-config
          ]
          ++ runtimeLibraries
          ++ lib.optionals stdenv.hostPlatform.isDarwin [darwin.cctools];
        env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibraries;
        };
      };
  };
}
