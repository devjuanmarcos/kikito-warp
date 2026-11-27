@echo off
set "TEMP=D:\DEVJUANMARCOS\PROJETOS\KIKITO WARP\target\windows-temp"
set "TMP=D:\DEVJUANMARCOS\PROJETOS\KIKITO WARP\target\windows-temp"
set "CARGO_BIN_NAME=oss"
set "WARP_APP_NAME=Kikito Terminal"
set "CARGO_FULL_PROFILE=rltoda"
set "CARGO_PROFILE_RLTODA_LTO=false"
set "CARGO_PROFILE_RLTODA_OPT_LEVEL=2"
set "CARGO_PROFILE_RLTODA_DEBUG=0"
set "CARGO_PROFILE_RLTODA_CODEGEN_UNITS=16"
set "CARGO_BUILD_JOBS=1"
call "D:\VSBuildToolsFresh\Common7\Tools\VsDevCmd.bat" -arch=x64 -host_arch=x64
if errorlevel 1 exit /b %errorlevel%
set "TEMP=D:\DEVJUANMARCOS\PROJETOS\KIKITO WARP\target\windows-temp"
set "TMP=D:\DEVJUANMARCOS\PROJETOS\KIKITO WARP\target\windows-temp"
cargo build -p warp --profile rltoda --bin warp-oss --features release_bundle,gui --target x86_64-pc-windows-msvc > "target\kikito-oss-build-final.log" 2>&1
set "buildexit=%errorlevel%"
echo %buildexit% > "target\kikito-build-exit-code.txt"
exit /b %buildexit%
