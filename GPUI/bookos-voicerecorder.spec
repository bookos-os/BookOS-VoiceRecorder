%global debug_package %{nil}
Name:           bookos-voicerecorder
Version:        0.7.0
Release:        1%{?dist}
Summary:        Grabadora de voz nativa de BookOS
License:        LicenseRef-BookOS
Requires:       vulkan-loader
Requires:       gstreamer1-plugins-base
Requires:       gstreamer1-plugins-good
Requires:       pulseaudio-utils
Requires:       xdg-utils
Requires:       /usr/bin/ffmpeg

%description
Grabadora de BookOS con GPUI, captura Opus, notas y transcripción local opcional.

%install
install -Dm755 %{raiz}/target/release/bookos-voicerecorder %{buildroot}%{_bindir}/bookos-voicerecorder
install -Dm644 %{raiz}/data/bookos-voicerecorder.desktop %{buildroot}%{_datadir}/applications/bookos-voicerecorder.desktop
install -Dm644 %{raiz}/data/bookos-voicerecorder.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/bookos-voicerecorder.svg

%files
%{_bindir}/bookos-voicerecorder
%{_datadir}/applications/bookos-voicerecorder.desktop
%{_datadir}/icons/hicolor/scalable/apps/bookos-voicerecorder.svg
