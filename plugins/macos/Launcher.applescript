-- Standalone Open With fallback and no-argument draft launcher.
on launchUploader(exports)
	set executablePath to POSIX path of (path to resource "commons-uploader")
	set commandLine to quoted form of executablePath
	repeat with imageFile in exports
		set commandLine to commandLine & " " & quoted form of (POSIX path of imageFile)
	end repeat
	do shell script commandLine & " </dev/null >/dev/null 2>&1 &"
end launchUploader

on run
	launchUploader({})
end run

on open exports
	launchUploader(exports)
end open
