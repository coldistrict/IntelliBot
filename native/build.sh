#!/bin/zsh
# Build native/build/IntelliBot.app from Rust and Swift. `--debug` builds faster and runs slower.
# Needs Apple's command line tools and Rust (`brew install rustup`), not Xcode.
set -euo pipefail
cd "${0:A:h}"
project=${PWD:h}
path=(/opt/homebrew/opt/rustup/bin $HOME/.cargo/bin $path)
app=build/IntelliBot.app
if [[ ${1:-} == --debug ]]; then profile=debug cargo=() swift=(-Onone)
else profile=release cargo=(--release) swift=(-O -whole-module-optimization); fi

# SwiftUI in the macOS 27 SDK needs a compiler plugin that only Xcode includes.
tools=$(xcode-select -p)
sdk=$tools/SDKs/MacOSX26.5.sdk
[[ -d $sdk ]] || sdk=$(xcrun --show-sdk-path)
export MACOSX_DEPLOYMENT_TARGET=15.0

cargo build --quiet --locked -p ib-engine --lib $cargo
mkdir -p $app/Contents/MacOS $app/Contents/Resources
swiftc $swift -swift-version 6 -parse-as-library -sdk $sdk \
  -target arm64-apple-macosx$MACOSX_DEPLOYMENT_TARGET -module-name IntelliBot \
  -I app/Support app/**/*.swift target/$profile/libib_engine.a -framework SystemConfiguration \
  -o $app/Contents/MacOS/IntelliBot

icon=$app/Contents/Resources/IntelliBot.icns
if [[ ! -f $icon ]]; then
  set=build/icon.iconset
  mkdir -p $set
  for size in 16 32 128 256 512; do
    sips -s format png -z $size $size app/Support/icon.svg --out $set/icon_${size}x$size.png >/dev/null
    sips -s format png -z $((size * 2)) $((size * 2)) app/Support/icon.svg \
      --out $set/icon_${size}x$size@2x.png >/dev/null
  done
  iconutil -c icns $set -o $icon
  rm -r $set
fi

plist=$app/Contents/Info.plist
plutil -create xml1 $plist
for pair in CFBundleIdentifier=local.intellibot.native CFBundleName=IntelliBot CFBundleExecutable=IntelliBot \
  CFBundleIconFile=IntelliBot CFBundlePackageType=APPL CFBundleShortVersionString=0.2.0 CFBundleVersion=2 \
  LSMinimumSystemVersion=$MACOSX_DEPLOYMENT_TARGET ProjectFolder=$project; do
  plutil -insert ${pair%%=*} -string ${pair#*=} $plist
done
plutil -insert NSHighResolutionCapable -bool true $plist

codesign --force --sign - $app
echo "Built native/$app"
