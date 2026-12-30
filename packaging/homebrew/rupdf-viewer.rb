# Homebrew Cask template for RuPDF Viewer (macOS, Release date: 2026-12-30)
# Update `version` and `sha256` values from the release SHA256SUMS.txt before publishing to a tap.
cask "rupdf-viewer" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.0-beta.3"
  sha256 arm:   "REPLACE_WITH_MACOS_ARM64_DMG_SHA256",
         intel: "REPLACE_WITH_MACOS_X86_64_DMG_SHA256"

  url "https://github.com/abelokoj/RuPDF/releases/download/v#{version}/RuPDF-Viewer-v#{version}-macos-#{arch}.dmg"
  name "RuPDF Viewer"
  desc "Pure-Rust multi-format desktop viewer for PDF, EPUB, XPS, CBZ, SVG, and Office files"
  homepage "https://github.com/abelokoj/RuPDF"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :monterey"

  app "RuPDF Viewer.app"

  zap trash: [
    "~/Library/Preferences/org.rupdf.viewer.plist",
    "~/Library/Saved Application State/org.rupdf.viewer.savedState",
  ]
end
