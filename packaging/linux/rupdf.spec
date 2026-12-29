%global debug_package %{nil}
%global __os_install_post %{nil}
%{!?_version:%global _version 0.1.0}

Name:           rupdf
Version:        %{_version}
Release:        1
Summary:        Pure-Rust multi-format document engine, CLI tools, MCP server, and viewer
License:        AGPL-3.0-or-later
URL:            https://github.com/abelokoj/rs-lab-2026
AutoReqProv:    no

%description
RuPDF is a pure-Rust multi-format document engine supporting PDF, EPUB, XPS,
CBZ, SVG, HTML, and Office formats. This package provides the rupdf CLI,
rupdf-raster rasterizer, rupdf-mcp server, and (on desktop builds) rupdf-viewer.

%install
rm -rf %{buildroot}
mkdir -p "%{_builddir}"
install -d %{buildroot}/usr/bin
install -m 0755 "%{_bindir}/rupdf" %{buildroot}/usr/bin/rupdf
install -m 0755 "%{_bindir}/rupdf-raster" %{buildroot}/usr/bin/rupdf-raster
install -m 0755 "%{_bindir}/rupdf-mcp" %{buildroot}/usr/bin/rupdf-mcp

filelist="%{_builddir}/rupdf.files"
: > "$filelist"
echo "/usr/bin/rupdf" >> "$filelist"
echo "/usr/bin/rupdf-raster" >> "$filelist"
echo "/usr/bin/rupdf-mcp" >> "$filelist"

if [ -f "%{_bindir}/rupdf-viewer" ]; then
    install -m 0755 "%{_bindir}/rupdf-viewer" %{buildroot}/usr/bin/rupdf-viewer
    echo "/usr/bin/rupdf-viewer" >> "$filelist"
    if [ -n "%{?_desktopfile}" ] && [ -f "%{?_desktopfile}" ]; then
        install -d %{buildroot}/usr/share/applications
        install -m 0644 "%{?_desktopfile}" %{buildroot}/usr/share/applications/rupdf-viewer.desktop
        echo "/usr/share/applications/rupdf-viewer.desktop" >> "$filelist"
    fi
fi

if [ -n "%{?_licensefile}" ] && [ -f "%{?_licensefile}" ]; then
    install -d %{buildroot}/usr/share/licenses/%{name}
    install -m 0644 "%{?_licensefile}" %{buildroot}/usr/share/licenses/%{name}/LICENSE
    echo "%%dir /usr/share/licenses/%{name}" >> "$filelist"
    echo "%%license /usr/share/licenses/%{name}/LICENSE" >> "$filelist"
fi

%files -f %{_builddir}/rupdf.files
%defattr(-,root,root,-)
