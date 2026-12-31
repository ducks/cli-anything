{
  description = "Standalone CLI project generator";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      eachSystem = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = eachSystem (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "cli-anything";
          version = "0.1.0";
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.makeWrapper ];
          postInstall = ''
            wrapProgram $out/bin/cli-anything --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.cargo pkgs.rustc pkgs.rustfmt ]}
          '';
          meta = {
            description = "Standalone CLI project generator";
            license = pkgs.lib.licenses.mit;
            mainProgram = "cli-anything";
            platforms = systems;
          };
        };
      });
      apps = eachSystem (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.default}/bin/cli-anything";
        };
      });
      devShells = eachSystem (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo
            rustc
            rustfmt
            clippy
            python3
            nixfmt
          ];
        };
      });
      formatter = eachSystem (pkgs: pkgs.nixfmt);
      checks = eachSystem (pkgs: {
        package = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        lint = self.packages.${pkgs.stdenv.hostPlatform.system}.default.overrideAttrs (old: {
          nativeBuildInputs = (old.nativeBuildInputs or [ ]) ++ [
            pkgs.clippy
            pkgs.rustfmt
          ];
          checkPhase = ''
            runHook preCheck
            cargo fmt --all -- --check
            cargo clippy --workspace --all-targets --offline -- -D warnings
            runHook postCheck
          '';
          doCheck = true;
        });
      });
    };
}
