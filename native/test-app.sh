#!/bin/zsh
# Build and run the Swift tests of the app's logic. They need Apple's command line tools, not Xcode.
set -euo pipefail
cd "${0:A:h}"
tools=$(xcode-select -p)
frameworks=$tools/Library/Developer/Frameworks
libraries=$tools/Library/Developer/usr/lib
[[ -d $frameworks ]] || { echo "Testing.framework is missing from $tools."; exit 1; }
sdk=$tools/SDKs/MacOSX26.5.sdk
[[ -d $sdk ]] || sdk=$(xcrun --show-sdk-path)
mkdir -p build
swiftc -Onone -swift-version 6 -parse-as-library -sdk $sdk \
  -target arm64-apple-macosx15.0 -module-name AppTests -F $frameworks -framework Testing \
  -Xlinker -rpath -Xlinker $frameworks -Xlinker -rpath -Xlinker $libraries \
  -plugin-path $tools/usr/lib/swift/host/plugins/testing \
  app/Logic/*.swift app-tests/*.swift -o build/app-tests
build/app-tests "$@"
