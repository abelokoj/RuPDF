# Homebrew Formula template for RuPDF CLI & MCP Server (Release date: 2026-12-30)
# Update `version` and each `sha256` from the release SHA256SUMS.txt before publishing to a tap.
class Rupdf < Formula
  desc "Pure-Rust multi-format document engine CLI and MCP server"
  homepage "https://github.com/abelokoj/RuPDF"
  version "0.1.0-beta.3"
  license "AGPL-3.0-or-later"

  on_macos do
    on_arm do
      url "https://github.com/abelokoj/RuPDF/releases/download/v#{version}/rupdf-v#{version}-macos-arm64.tar.gz"
      sha256 "REPLACE_WITH_MACOS_ARM64_SHA256"
    end

    on_intel do
      url "https://github.com/abelokoj/RuPDF/releases/download/v#{version}/rupdf-v#{version}-macos-x86_64.tar.gz"
      sha256 "REPLACE_WITH_MACOS_X86_64_SHA256"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/abelokoj/RuPDF/releases/download/v#{version}/rupdf-v#{version}-linux-aarch64.tar.gz"
      sha256 "REPLACE_WITH_LINUX_AARCH64_SHA256"
    end

    on_intel do
      url "https://github.com/abelokoj/RuPDF/releases/download/v#{version}/rupdf-v#{version}-linux-x86_64.tar.gz"
      sha256 "REPLACE_WITH_LINUX_X86_64_SHA256"
    end
  end

  def install
    bin.install "rupdf"
    bin.install "rupdf-mcp"
    bin.install_symlink "rupdf" => "rupdf-raster"
    doc.install "LICENSE" if File.exist?("LICENSE")
  end

  test do
    assert_match "rupdf", shell_output("#{bin}/rupdf --version")
    assert_match "rupdf", shell_output("#{bin}/rupdf-raster --version")
  end
end
