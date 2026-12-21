@echo off
setlocal
rem Compile against the user's installed Capture One interface without redistributing it.
cd /d "%~dp0"
set "sdk=%~1"
if not defined sdk for /d %%D in ("%ProgramFiles%\Capture One*" "%ProgramFiles%\Phase One*") do (
    for /r "%%~fD" %%F in (PhaseOne.Plugin.dll) do if exist "%%~fF" set "sdk=%%~fF"
)
if not defined sdk (
    echo Drag PhaseOne.Plugin.dll from your Capture One installation onto Install.cmd.
    echo You can also select commons-uploader.exe directly in the export recipe.
    pause
    exit /b 1
)
set "compiler=%SystemRoot%\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
set "dest=%LOCALAPPDATA%\CaptureOne\Plugins\org.vitaly.commons"
if not exist "%dest%" mkdir "%dest%" || goto failed
"%compiler%" /nologo /target:library /platform:x64 /optimize+ /reference:"%sdk%" /out:"%dest%\CommonsUploader.dll" CommonsUploader.cs || goto failed
copy /y commons-uploader.exe "%dest%\" >nul || goto failed
copy /y manifest.xml "%dest%\" >nul || goto failed
echo Installed. Open Capture One and enable Commons Uploader in Preferences, Plugins.
if not defined CI pause
exit /b 0
:failed
echo Close Capture One and check the .NET Framework installation and plugin directory.
if not defined CI pause
exit /b 1
