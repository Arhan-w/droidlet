class Droidlet < Formula
  desc "Ultra-light Android emulator runner, bzImage loader & WHPX/KVM/HVF micro-VMM in pure Rust"
  homepage "https://github.com/Arhan-w/droidlet"
  version "2.0.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/Arhan-w/droidlet/releases/download/v2.0.0/droidlet-macos-arm64.tar.gz"
      # Replace with SHA-256 from droidlet-macos-arm64.tar.gz.sha256 after CI publishes v2.0.0
      sha256 :no_check
    else
      url "https://github.com/Arhan-w/droidlet/releases/download/v2.0.0/droidlet-macos-x86_64.tar.gz"
      # Replace with SHA-256 from droidlet-macos-x86_64.tar.gz.sha256 after CI publishes v2.0.0
      sha256 :no_check
    end
  end

  on_linux do
    url "https://github.com/Arhan-w/droidlet/releases/download/v2.0.0/droidlet-linux-x86_64.tar.gz"
    # Replace with SHA-256 from droidlet-linux-x86_64.tar.gz.sha256 after CI publishes v2.0.0
    sha256 :no_check
  end

  def install
    bin.install "droidlet"
    pkgshare.install "entitlements/droidlet.entitlements" if File.exist?("entitlements/droidlet.entitlements")
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/droidlet version")
  end
end
