{
  description = "Plays Roblox on Linux with a launcher and a runtime of its own";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      pkgs = nixpkgs.legacyPackages.x86_64-linux;
      libraries = with pkgs; [
        alsa-lib
        curl
        ffmpeg
        fontconfig
        freetype
        libGL
        libjpeg_turbo
        libwebp
        libx11
        libxcursor
        libxext
        libxi
        libxkbcommon
        libxrandr
        pipewire
        vulkan-loader
        wayland
        zlib
      ];
    in
    {
      packages.x86_64-linux.default = pkgs.rustPlatform.buildRustPackage {
        pname = "yx";
        version = (fromTOML (builtins.readFile ./Cargo.toml)).package.version;
        src = self;
        cargoLock.lockFile = ./Cargo.lock;
        env.YX_BUILD = self.shortRev or "nix";
        doCheck = false;
        postFixup = ''
          patchelf --add-rpath ${pkgs.lib.makeLibraryPath libraries} $out/bin/yx
        '';
        meta = {
          mainProgram = "yx";
          license = pkgs.lib.licenses.mit;
          platforms = [ "x86_64-linux" ];
        };
      };
    };
}
