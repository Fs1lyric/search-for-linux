{ pkgs ? import /nix/store/iiw60r2yb6h20ig5c653p7zz70ikav69-nixos-26.11.2320.ff8c1669a92f/nixos {} }:
pkgs.symlinkJoin {
  name = "search-lab-runtime";
  paths = (with pkgs; [ gtk4 webkitgtk_6_0 libsecret glib-networking ])
    ++ (with pkgs.gst_all_1; [
      gst-plugins-base gst-plugins-good gst-plugins-bad gst-plugins-ugly gst-libav
    ]);
  postBuild = ''
    ln -s ${pkgs.pipewire}/lib/gstreamer-1.0/libgstpipewire.so "$out/lib/gstreamer-1.0/libgstpipewire.so"
    test -r "$out/lib/gstreamer-1.0/libgstpipewire.so"
  '';
}
