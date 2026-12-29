#!/bin/zsh
# Open the app with invented markets and model replies, in its own database `intellibot_demo`.
# It needs no API keys and costs nothing. Quit the app to stop.
set -euo pipefail
cd "${0:A:h}/.."
path+=(/opt/homebrew/opt/postgresql@16/bin)
port=8765
folder=build/demo
app=build/IntelliBot.app/Contents/MacOS/IntelliBot

databases=$(psql -h /tmp -p 5433 -d postgres -Atc 'SELECT datname FROM pg_database')
[[ $'\n'$databases$'\n' == *$'\n'intellibot_demo$'\n'* ]] || createdb -h /tmp -p 5433 intellibot_demo

/usr/bin/python3 demo/server.py $port &
trap "kill $!" EXIT

mkdir -p $folder
demo=http://127.0.0.1:$port
cat >$folder/settings.env <<END
DATABASE_URL=postgresql://$USER@localhost/intellibot_demo?host=/tmp&port=5433
OPENAI_BASE_URL=$demo/openai
XAI_BASE_URL=$demo/xai
TAVILY_BASE_URL=$demo/tavily
POLYMARKET_GAMMA_BASE_URL=$demo/gamma
POLYMARKET_DATA_BASE_URL=$demo/data
OPENAI_API_KEY=demo
XAI_API_KEY=demo
TAVILY_API_KEY=demo
END

# Its own Keychain name, log and backup folder keep it apart from your research.
export INTELLIBOT_SETTINGS=$PWD/$folder/settings.env INTELLIBOT_KEYCHAIN=IntelliBot-demo
export INTELLIBOT_LOG=$PWD/$folder/app.log INTELLIBOT_BACKUPS=$PWD/$folder/backups
$app -secondBackupFolder ""
