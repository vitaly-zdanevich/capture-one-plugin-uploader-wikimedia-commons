cask "capture-one-commons-uploader" do
  version "0.2.0"
  sha256 "91f56900b2eb5fc3af01c472597bf9a2d7da39e6cef8f74859a4dcb877ffe7ef"

  url "https://github.com/vitaly-zdanevich/capture-one-plugin-uploader-wikimedia-commons/releases/download/v#{version}/Commons-Uploader-macOS.zip"
  name "Commons Uploader for Capture One"
  desc "Review Capture One exports and upload them to Wikimedia Commons"
  homepage "https://github.com/vitaly-zdanevich/capture-one-plugin-uploader-wikimedia-commons"

  depends_on macos: :any

  app "Commons Uploader.app"
  artifact "Commons Uploader.coplugin",
           target: "~/Library/Application Support/Capture One/Plug-ins/Commons Uploader.coplugin"

  caveats <<~EOS
    Open Capture One and enable Commons Uploader in Settings > Plugins.
    This build is signed ad hoc and has no Apple notarization.
  EOS
end
