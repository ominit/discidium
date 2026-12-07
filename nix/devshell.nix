{
  perSystem = {
    lib,
    pkgs,
    runtimeLibraries,
    ...
  }: {
    baseline.devShell = {
      packages = with pkgs;
        [
          cargo-edit
          cargo-msrv
          cargo-watch
          cargo-deny
        ]
        ++ runtimeLibraries
        ++ lib.optionals stdenv.hostPlatform.isDarwin [darwin.cctools];
      env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
        LD_LIBRARY_PATH = lib.makeLibraryPath runtimeLibraries;
      };
    };
  };
}
