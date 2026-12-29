#!/bin/zsh
# Build mac/build/IntelliBot.app. Needs only Apple's command line tools.
set -euo pipefail
cd "${0:A:h}"
project=${PWD:h}
app=build/IntelliBot.app
rm -rf build
mkdir -p $app/Contents/MacOS $app/Contents/Resources build/icon.iconset

swiftc -O -swift-version 5 IntelliBot.swift -o $app/Contents/MacOS/IntelliBot

for size in 16 32 128 256 512; do
  sips -s format png -z $size $size ../frontend/app/icon.svg --out build/icon.iconset/icon_${size}x$size.png >/dev/null
  sips -s format png -z $((size * 2)) $((size * 2)) ../frontend/app/icon.svg --out build/icon.iconset/icon_${size}x$size@2x.png >/dev/null
done
iconutil -c icns build/icon.iconset -o $app/Contents/Resources/IntelliBot.icns
rm -r build/icon.iconset

plist=$app/Contents/Info.plist
plutil -create xml1 $plist
for pair in CFBundleIdentifier=local.intellibot CFBundleName=IntelliBot CFBundleExecutable=IntelliBot \
  CFBundleIconFile=IntelliBot CFBundlePackageType=APPL CFBundleShortVersionString=0.1.0 CFBundleVersion=1 \
  LSMinimumSystemVersion=14.0 ProjectFolder=$project; do
  plutil -insert ${pair%%=*} -string ${pair#*=} $plist
done
plutil -insert NSHighResolutionCapable -bool true $plist
plutil -insert NSAppTransportSecurity -json '{"NSAllowsLocalNetworking":true}' $plist

codesign --force --sign - $app
echo "Built mac/$app"
