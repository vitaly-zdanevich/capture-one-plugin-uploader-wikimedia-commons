# Capture One uploader for Wikimedia Commons

Review JPEG, PNG and TIFF exports from Capture One and publish your own photographs to [Wikimedia Commons](https://commons.wikimedia.org/). A native **Open With** plugin starts a Rust application that opens a review form in your default browser. You decide when to publish each photo.

![Commons Uploader showing a photo of Marjanishvili Theatre in Tbilisi, batch renaming controls and file details for Wikimedia Commons](screenshot.jpg)

**Compatibility.** The macOS plugin was tested in Capture One with JPEG exports. PNG and TIFF support requires version 0.2.0 or later. The Windows plugin still needs testing inside Capture One. Both packages include a standalone launcher so you can also use the export recipe directly. The builds are independent of Capture One and Wikimedia. The macOS package is signed ad hoc and has no Apple notarization. The Windows executable is unsigned.

## Install

Use [Homebrew on macOS](#macos-with-homebrew) or [Scoop on Windows](#windows-with-scoop). For manual installation, download the platform ZIP from **Assets** in [release 0.2.0](https://github.com/vitaly-zdanevich/capture-one-plugin-uploader-wikimedia-commons/releases/tag/v0.2.0). The automatically generated source archives contain source code only.

### Windows x64

1. Close Capture One. Extract `Commons-Uploader-Windows.zip` to a permanent folder.
2. Double-click `Install.cmd`. It uses the .NET Framework compiler included with Windows and the installed Capture One interface to build the small plugin locally. The uploader itself is prebuilt.
3. If automatic detection fails, locate `PhaseOne.Plugin.dll` in the Capture One installation and drag it onto `Install.cmd`. The installer writes the plugin under `%LOCALAPPDATA%\CaptureOne\Plugins\org.vitaly.commons`.
4. Open Capture One. In **Edit → Preferences → Plugins**, enable **Commons Uploader**.

If the plugin is unavailable, choose the extracted `commons-uploader.exe` as the external application in your export recipe. You can also drag several exports onto the executable.

#### Windows with Scoop

With [Scoop](https://scoop.sh/) and Git installed, run in PowerShell:

```powershell
scoop bucket add capture-one-commons https://github.com/vitaly-zdanevich/capture-one-plugin-uploader-wikimedia-commons
scoop install capture-one-commons/capture-one-commons-uploader
```

Scoop adds **Commons Uploader** to the Start menu. To install the plugin, close Capture One, run **Install Commons Uploader for Capture One** from the Start menu, then enable it in **Edit → Preferences → Plugins**. Run the installer again after a Scoop update.

The plugin has its own copy of the uploader in `%LOCALAPPDATA%\CaptureOne\Plugins\org.vitaly.commons`. To remove that copy, close Capture One and delete that folder.

### macOS on Apple silicon or Intel

1. Extract `Commons-Uploader-macOS.zip`. Move `Commons Uploader.app` to Applications. Keep the app for reopening drafts.
2. Double-click `Commons Uploader.coplugin` to install it. Alternatively, open **Capture One → Settings → Plugins**, click **+** and select the bundle. Enable **Commons Uploader**.
3. If the plugin is unavailable, choose `Commons Uploader.app` in the export recipe or drag exports onto the app. macOS may ask you to approve the application. Check the download source and the release checksum before opening a test build.

See [Capture One's plugin installation instructions](https://support.captureone.com/hc/en-us/articles/360002659798-Installing-a-plugin-for-publishing-images).

#### macOS with Homebrew

Close Capture One. If you already installed the app and plugin manually, move those copies aside first. To install both from this project's [Homebrew](https://brew.sh/) tap, run:

```sh
brew tap vitaly-zdanevich/capture-one https://github.com/vitaly-zdanevich/capture-one-plugin-uploader-wikimedia-commons.git
brew install --cask vitaly-zdanevich/capture-one/capture-one-commons-uploader
```

If Homebrew asks you to trust the cask, review the [cask file](Casks/capture-one-commons-uploader.rb) first. To trust just this uploader, run `brew trust --cask vitaly-zdanevich/capture-one/capture-one-commons-uploader` and repeat the install command.

Open **Capture One → Settings → Plugins** and enable **Commons Uploader**.

## Try it without publishing

1. In Capture One, create an export recipe named **Wikimedia Commons**. Choose **JPEG** (`.jpg`, `.jpeg`), **PNG** (`.png`) or **TIFF** (`.tif`, `.tiff`). High-quality JPEG in sRGB is a good starting point for photographs. Choose a persistent output folder. The uploader needs the exported files to reopen drafts.
2. Choose **Upload to Wikimedia Commons** or the standalone application in the recipe's **Open With** field. Export a photo. Using the recipe ensures that your edits are rendered. The separate **Image → Open With** command can send the unedited original.
3. Check the preview, public filename, date, author and camera position. Try a category and follow its link. An identical file already on Commons should display a link to its file page.
4. Click **Save & close** and open the standalone launcher without any files. Your unfinished edits should reappear. You can test all these steps without signing in or publishing.

Capture One may send exports individually. To rename several photos together, open them as one selection with the standalone launcher. You can mix formats. See [opening processed files in an external application](https://support.captureone.com/hc/en-us/articles/360002634577-Opening-processed-files-with-an-external-application), [Capture One export formats](https://support.captureone.com/hc/en-us/articles/360021057478-Format-and-Size) and [Commons file types](https://commons.wikimedia.org/wiki/Commons:File_types).

**TIFF previews** are generated locally as small 8-bit PNGs for browser compatibility. Check the original for precise color and detail, or if a preview is unavailable. The uploader sends the original TIFF, including its full bit depth.

## Prepare your upload

- **Title** becomes the public filename. The uploader adds the extension from the export (`.jpg`, `.png`, `.tif` or `.tiff`). Generic names such as `IMG_0001.jpg`, `DSC_0042.png`, dates and numeric sequences are blocked. The queue previews the final names. Original files stay unchanged.
- **Batch rename** applies a [Rust regular expression](https://docs.rs/regex/latest/regex/#syntax) to the title without its extension, then adds the prefix. Use `^IMG_` and `Batumi_` to turn `IMG_0001.jpg` into `Batumi_0001.jpg`. Alternatively set the prefix to `Batumi sunset ` including the trailing space. Use `$1` to insert the first captured group.
- **Description, Author and Capture date** use EXIF ImageDescription, Artist and DateTimeOriginal when available. A blank author credits the signed-in account. Enter descriptions and author names as plain text.
- **License** defaults to [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). You can select CC BY-SA 4.0 or CC0. The file page identifies the source as your own work. Read [Commons licensing guidance](https://commons.wikimedia.org/wiki/Commons:Licensing) before publishing.
- **Categories** suggests recently used categories on focus and searches Commons as you type. Click a suggestion or press Enter to add your text. Click a category to open its page. Use × to remove it.
- **Camera location** comes from EXIF GPS. You can enter decimal coordinates or open the map, pan, zoom and click to set the [camera location](https://commons.wikimedia.org/wiki/Template:Location). Opening the map requests tiles for the visible area from [OpenStreetMap](https://www.openstreetmap.org/copyright).

**Privacy matters.** The original export is uploaded unchanged, including its embedded metadata. Editing or clearing the map pin changes the Commons file page only. To remove sensitive GPS information, exclude it from the export itself and reopen the new file. The uploader checks each selected export's SHA-1 on Commons before transferring photo data. This sends the hash to Commons. Category searches send the typed query.

## Sign in and publish

Use your regular Wikimedia username and password, with an authenticator code when required. If Commons requires another browser challenge, choose **Bot Password** and use a scoped [Bot Password](https://commons.wikimedia.org/wiki/Special:BotPasswords) from the same account. Allow **Upload new files** and **Create, edit, and move pages**. Enter the generated `Username@AppName` and password.

**Remember me** stores the password in macOS Keychain or Windows Credential Manager. On reopening, choose **Sign in** with the saved password field blank. You may still need a fresh authenticator code. **Sign out & forget** removes the saved credential. Passwords, codes and session cookies are excluded from drafts.

Confirm that the photo is your own work and click **Upload to Commons**. A successful upload is public. The uploader checks [SHA-1 matches](https://www.mediawiki.org/wiki/API:Allimages) before transfer and links to an existing file when possible. Filename conflicts remain editable. It never automatically overrides upload warnings.

## Resume a draft or an interrupted transfer

Open the standalone launcher without arguments, or reopen the same export. The uploader saves draft metadata and paths, up to 50 recent categories, and the account name and file key for an interrupted transfer. No additional image copy is stored. Keep the exports in place. Changed or missing files are flagged.

- Windows stores state in `%LOCALAPPDATA%\CaptureOneCommons`.
- macOS stores state in `~/Library/Application Support/CaptureOneCommons`.
- Linux development builds use `~/.local/share/CaptureOneCommons`.

Review the photo, sign in and approve the upload again. The uploader streams 4 MiB chunks and retries temporary failures up to three times. It checks the saved position with Commons and can restart an expired upload. **Discard draft** removes local progress and leaves the export in place.

The editor listens on a random loopback port. Treat the tab URL as private. **Save & close** stops the editor. An idle editor shuts down after 30 minutes.

## Development

Use stable Rust, Node.js 24 and npm. The Rust binary embeds the entire interface. The Windows bridge uses C# and the macOS bundle uses Objective-C. The vendor SDK is excluded.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
npm ci
npm run lint
npm test
cargo run --locked -- /path/to/one.jpg /path/to/two.png /path/to/three.tif
```

On Linux, run `npx playwright install --with-deps chromium webkit` followed by `npm run test:browser` to test the actual editor against mock responses. Run `bash tests/coverage.sh` with jq and LLVM tools matching rustc for a Rust coverage report.

CI checks pushes and pull requests on Linux, Windows and macOS. Successful branch pushes produce prereleases tagged `build-<commit SHA>` with both platform archives and checksums. Pull requests only produce workflow artifacts.

For a package update, attach both ZIPs and `SHA256SUMS` from the same CI build to its `v<version>` release. Update the versions and checksums in the [Homebrew cask](Casks/capture-one-commons-uploader.rb) and [Scoop manifest](bucket/capture-one-commons-uploader.json), the Windows ZIP URL and the manual download link above.

### References

- [Capture One developer portal](https://www.captureone.com/en/partnerships/developer), [Windows Immich Publisher](https://github.com/ahavriluk/capture-one-immich-publisher) and [macOS plugin interface research](https://github.com/LrGenius/LrGeniusAI/tree/main/capture-one).
- [MediaWiki login](https://www.mediawiki.org/wiki/API:Login), [prefix search](https://www.mediawiki.org/wiki/API:Prefixsearch) and [chunked uploads](https://www.mediawiki.org/wiki/API:Upload).
- [PWA Wikimedia Commons Uploader](https://github.com/vitaly-zdanevich/PWAWikimediaCommonsUploader) provided the filename rules and workflow reference. See also the [gThumb uploader](https://gitlab.com/vitaly-zdanevich/upload_to_commons_with_categories_from_iptc) and [other Commons upload tools](https://commons.wikimedia.org/wiki/Commons:Upload_tools).

[MIT license](LICENSE)
