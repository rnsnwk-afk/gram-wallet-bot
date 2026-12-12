#!/data/data/com.termux/files/usr/bin/bash
set -eu
cd "$(dirname "$0")"
umask 077
if [ ! -d chains/node_modules ]; then
  npm ci --prefix chains --ignore-scripts
fi
cargo test -j 1
cargo build -j 1
if [ -z "${ASTRAL_WALLET_BOT_ID:-}" ] && [ -r data-mainnet/wallet-bot-id ]; then
  IFS= read -r ASTRAL_WALLET_BOT_ID < data-mainnet/wallet-bot-id
  export ASTRAL_WALLET_BOT_ID
fi
if [ -z "${BOT_TOKEN:-}" ] && [ -r data-mainnet/bot-token ]; then
  IFS= read -r BOT_TOKEN < data-mainnet/bot-token
fi
if [ -z "${BOT_TOKEN:-}" ]; then
  read -rsp "Токен бота из BotFather: " BOT_TOKEN
  echo
fi
export BOT_TOKEN
if [ -z "${ASTRAL_CHECK_MEDIA_CHAT_ID:-}" ] && [ -r data-mainnet/check-media-chat ]; then
  IFS= read -r ASTRAL_CHECK_MEDIA_CHAT_ID < data-mainnet/check-media-chat
  export ASTRAL_CHECK_MEDIA_CHAT_ID
fi
export ASTRAL_MINI_APP_LISTEN="${ASTRAL_MINI_APP_LISTEN:-127.0.0.1:8787}"
if [ -z "${ASTRAL_MINI_APP_URL:-}" ] && [ -r data-mainnet/mini-app-url ]; then
  IFS= read -r ASTRAL_MINI_APP_URL < data-mainnet/mini-app-url
  export ASTRAL_MINI_APP_URL
fi
exec ./target/debug/gram-bot
