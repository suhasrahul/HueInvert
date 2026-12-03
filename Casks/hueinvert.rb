# Homebrew cask for HueInvert. version + sha256 are bumped by .github/workflows/release.yml.
#
#   brew tap suhasrahul/hueinvert https://github.com/suhasrahul/HueInvert
#   brew install --cask hueinvert
#   brew upgrade --cask hueinvert
cask "hueinvert" do
  version "2.0.1"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/suhasrahul/HueInvert/releases/download/v#{version}/HueInvert-#{version}.dmg"
  name "HueInvert"
  desc "Hue-preserving dark mode for any single window"
  homepage "https://github.com/suhasrahul/HueInvert"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :sonoma"

  app "HueInvert.app"

  # Signed with HueInvert's own (stable, self-signed) certificate, not notarized by Apple:
  # clear the download quarantine so Gatekeeper lets it open. The stable signature also
  # means the Screen Recording permission survives `brew upgrade`.
  postflight do
    system_command "/usr/bin/xattr",
                   args: ["-dr", "com.apple.quarantine", "#{appdir}/HueInvert.app"]
  end

  uninstall quit: "dev.hueinvert.HueInvert"

  zap trash: "~/Library/Preferences/dev.hueinvert.HueInvert.plist"
end
