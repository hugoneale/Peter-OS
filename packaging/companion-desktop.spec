# Built by packaging/build-rpm.sh, which compiles the program first.
%global debug_package %{nil}

Name:           companion-desktop
Version:        %{companion_version}
Release:        1%{?dist}
Summary:        A calm, simple desktop for people who find computers difficult
License:        LicenseRef-Proprietary AND OFL-1.1-RFN AND CC-BY-3.0 AND Bitstream-Vera
ExclusiveArch:  x86_64 aarch64

# Loaded while running, so RPM cannot find these by itself.
Requires:       libX11 libX11-xcb libXcursor libXi libxkbcommon libxkbcommon-x11
Requires:       libglvnd-egl libglvnd-glx
Requires:       xdg-utils hicolor-icon-theme
Recommends:     speech-dispatcher-utils
# Lets the voice and microphone use whatever Fedora has chosen in Sound settings.
Recommends:     (pipewire-alsa if pipewire)
Requires:       poppler-utils qpdf
Recommends:     cups-client
# Phones, cameras, USB sticks and wireless devices.
Recommends:     udisks2 bluez gvfs-client gvfs-mtp gvfs-gphoto2 gvfs-afc
Recommends:     (xorg-x11-server-Xwayland if gnome-shell)
# Letters, spreadsheets and slides are drawn by LibreOffice's own engine.
Recommends:     libreoffice-writer libreoffice-calc libreoffice-impress hunspell-en-GB
# Music and films.
Requires:       gstreamer1-plugins-base gstreamer1-plugins-good
Recommends:     gstreamer1-plugin-openh264 gstreamer1-plugin-libav
# Wi-Fi, sound, and the browser that video calls open in.
Recommends:     NetworkManager-wifi wireplumber firefox

%description
Companion Desktop opens full screen over the normal desktop with large, plainly
named buttons that never move. The normal desktop is always one button away.

%install
install -Dm755 %{companion_source}/target/release/CompanionDesktop %{buildroot}%{_bindir}/companion-desktop
install -Dm755 %{companion_source}/target/release/companion-safeserf %{buildroot}%{_libexecdir}/companion-desktop/companion-safeserf
install -Dm755 %{companion_source}/target/release/companion-office %{buildroot}%{_libexecdir}/companion-desktop/companion-office
install -Dm755 %{companion_source}/target/release/companion-player %{buildroot}%{_libexecdir}/companion-desktop/companion-player
install -Dm644 %{companion_source}/packaging/companion-desktop.desktop %{buildroot}%{_datadir}/applications/companion-desktop.desktop
install -Dm644 %{companion_source}/assets/icon.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/companion-desktop.png
install -Dm644 %{companion_source}/crates/core/data/ABOUT.md %{buildroot}%{_datadir}/licenses/companion-desktop/words.md
install -Dm644 %{companion_source}/crates/sense/data/NOTICE %{buildroot}%{_datadir}/licenses/companion-desktop/meanings-and-faces.txt
install -Dm644 %{companion_source}/assets/AtkinsonHyperlegible-OFL.txt %{buildroot}%{_datadir}/licenses/companion-desktop/AtkinsonHyperlegible-OFL.txt
install -Dm644 %{companion_source}/assets/LibreBaskerville-OFL.txt %{buildroot}%{_datadir}/licenses/companion-desktop/LibreBaskerville-OFL.txt

for font in OpenDyslexic LiberationSans; do
  install -Dm644 %{companion_source}/assets/$font-LICENSE.txt %{buildroot}%{_datadir}/licenses/companion-desktop/$font-LICENSE.txt
done

%files
%{_bindir}/companion-desktop
%{_libexecdir}/companion-desktop/
%{_datadir}/applications/companion-desktop.desktop
%{_datadir}/icons/hicolor/256x256/apps/companion-desktop.png
%license %{_datadir}/licenses/companion-desktop/
