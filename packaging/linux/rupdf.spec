%global debug_package %{nil}
%global __os_install_post %{nil}
%{!?_version:%global _version 0.1.0~beta.4}
%{!?_build_version:%global _build_version 0.1.0-beta.4}
%{!?_release_date:%global _release_date 2026-12-30}
%{!?_has_viewer:%global _has_viewer 0}

Name:           rupdf
Version:        %{_version}
Release:        1
Summary:        Pure-Rust multi-format document engine CLI and MCP server
License:        AGPL-3.0-or-later
URL:            https://github.com/abelokoj/RuPDF
AutoReqProv:    no

%description
RuPDF is a pure-Rust multi-format document engine supporting PDF, EPUB, XPS,
CBZ, SVG, HTML, and Office formats. This package provides the rupdf CLI
(including the rupdf-raster multicall entry point) and rupdf-mcp server.
Release: %{_build_version} (%{_release_date}).

%if 0%{?_has_viewer}
%package -n rupdf-viewer
Summary:        Pure-Rust multi-format desktop document viewer
License:        AGPL-3.0-or-later
URL:            https://github.com/abelokoj/RuPDF
AutoReqProv:    no

%description -n rupdf-viewer
RuPDF Viewer is a native pure-Rust desktop viewer for PDF, EPUB, XPS, CBZ,
SVG, HTML, and Office documents.
Release: %{_build_version} (%{_release_date}).
%endif

%install
rm -rf %{buildroot}
mkdir -p "%{_builddir}"
install -d %{buildroot}/usr/bin
install -m 0755 "%{_bindir}/rupdf" %{buildroot}/usr/bin/rupdf
ln -s rupdf %{buildroot}/usr/bin/rupdf-raster
install -m 0755 "%{_bindir}/rupdf-mcp" %{buildroot}/usr/bin/rupdf-mcp

filelist="%{_builddir}/rupdf.files"
: > "$filelist"
echo "/usr/bin/rupdf" >> "$filelist"
echo "/usr/bin/rupdf-raster" >> "$filelist"
echo "/usr/bin/rupdf-mcp" >> "$filelist"

if [ -n "%{?_licensefile}" ] && [ -f "%{?_licensefile}" ]; then
    install -d %{buildroot}/usr/share/licenses/%{name}
    install -m 0644 "%{?_licensefile}" %{buildroot}/usr/share/licenses/%{name}/LICENSE
    echo "%%dir /usr/share/licenses/%{name}" >> "$filelist"
    echo "%%license /usr/share/licenses/%{name}/LICENSE" >> "$filelist"
fi

%if 0%{?_has_viewer}
viewerlist="%{_builddir}/rupdf-viewer.files"
: > "$viewerlist"
if [ -f "%{_bindir}/rupdf-viewer" ]; then
    install -m 0755 "%{_bindir}/rupdf-viewer" %{buildroot}/usr/bin/rupdf-viewer
    echo "/usr/bin/rupdf-viewer" >> "$viewerlist"
    if [ -n "%{?_desktopfile}" ] && [ -f "%{?_desktopfile}" ]; then
        install -d %{buildroot}/usr/share/applications
        install -m 0644 "%{?_desktopfile}" %{buildroot}/usr/share/applications/rupdf-viewer.desktop
        echo "/usr/share/applications/rupdf-viewer.desktop" >> "$viewerlist"
    fi
    if [ -n "%{?_iconfile}" ] && [ -f "%{?_iconfile}" ]; then
        install -d %{buildroot}/usr/share/icons/hicolor/scalable/apps
        install -m 0644 "%{?_iconfile}" %{buildroot}/usr/share/icons/hicolor/scalable/apps/rupdf-viewer.svg
        echo "/usr/share/icons/hicolor/scalable/apps/rupdf-viewer.svg" >> "$viewerlist"
    fi
    if [ -n "%{?_licensefile}" ] && [ -f "%{?_licensefile}" ]; then
        install -d %{buildroot}/usr/share/licenses/rupdf-viewer
        install -m 0644 "%{?_licensefile}" %{buildroot}/usr/share/licenses/rupdf-viewer/LICENSE
        echo "%%dir /usr/share/licenses/rupdf-viewer" >> "$viewerlist"
        echo "%%license /usr/share/licenses/rupdf-viewer/LICENSE" >> "$viewerlist"
    fi
fi
%endif

%files -f %{_builddir}/rupdf.files
%defattr(-,root,root,-)

%if 0%{?_has_viewer}
%files -n rupdf-viewer -f %{_builddir}/rupdf-viewer.files
%defattr(-,root,root,-)
%endif
