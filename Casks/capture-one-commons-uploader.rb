cask "capture-one-commons-uploader" do
  version "0.1.1"
  sha256 "1546dece3425b466e1d024aa9691b218f3b52ea67238d7f8349b4bbf4c996981"

  url "https://github.com/vitaly-zdanevich/capture-one-plugin-uploader-wikimedia-commons/releases/download/build-1c9bf514272029b96296d2df1c073118a1242cb2/Commons-Uploader-macOS.zip"
  name "Commons Uploader for Capture One"
  desc "Review Capture One JPEG exports and upload them to Wikimedia Commons"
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
