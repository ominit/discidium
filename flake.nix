{
  description = "discidium";

  outputs = inputs:
    inputs.baseline.lib.mkFlake {inherit inputs;} {
      systems = [
        "aarch64-darwin"
        "x86_64-linux"
      ];
      imports = [./nix];
    };

  inputs = {
    baseline.url = "github:ominit/baseline";
    nixpkgs.follows = "baseline/nixpkgs";
  };
}
