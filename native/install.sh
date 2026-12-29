#!/bin/zsh
# Build the app and put it in ~/Applications, or in the folder given. Quit IntelliBot first.
set -euo pipefail
folder=${1:-$HOME/Applications}
app=$folder/IntelliBot.app
if pgrep -qf "^$app/Contents/MacOS/IntelliBot"; then
  echo "IntelliBot is open. Quit it, then run this again."
  exit 1
fi
"${0:A:h}/build.sh"
mkdir -p "$folder"
new=$folder/.IntelliBot-new.app
rm -rf "$new"
ditto "${0:A:h}/build/IntelliBot.app" "$new"
rm -rf "$app"
mv "$new" "$app"
echo "Installed $app"
echo "When it opens, macOS asks for your Mac password to read your saved keys. Choose Always Allow."
