{ pkgs ? import /nix/store/iiw60r2yb6h20ig5c653p7zz70ikav69-nixos-26.11.2320.ff8c1669a92f/nixos {} }:
pkgs.mkShell {
  nativeBuildInputs = with pkgs; [ cargo rustc pkg-config ];
  buildInputs = with pkgs; [ gtk4 webkitgtk_6_0 libsoup_3 libsecret ];
}
