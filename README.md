<p align="center">
  <picture>
    <source media="(max-width: 576px)" srcset="docs/readme/compact.svg">
    <img src="docs/readme/cover.svg" width="100%" alt="GRAM Wallet Bot — Кошелёк для GRAM и USDT">
  </picture>
</p>

<p align="center">
  <a href="#start"><img src="docs/readme/start-mint.svg" alt="Запуск" width="112"></a> &nbsp;
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/archive/refs/heads/main.zip"><img src="docs/readme/zip.svg" alt="Скачать ZIP" width="147"></a>
</p>

<p align="center"><strong>Кошелёк GRAM и USDT (TON) в Telegram на Rust с Mini App</strong></p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/Node.js-339933?logo=nodedotjs&logoColor=white" alt="Node.js">
  <img src="https://img.shields.io/badge/TON-0098EA?logo=ton&logoColor=white" alt="TON">
  <img src="https://img.shields.io/badge/SQLite-003B57?logo=sqlite&logoColor=white" alt="SQLite">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-View_and_Reference-lightgrey" alt="View and Reference License"></a>
</p>

## <a><img src="docs/readme/wallet.svg" width="35" alt="" align="absmiddle"></a>О проекте

Кастодиальный кошелёк в Telegram на **Rust**: каждый Telegram ID получает свой постоянный адрес TON Wallet V4R2.

- Баланс **GRAM** и **USDT** (jetton) в сети TON, пополнение, вывод на любой адрес с подтверждением.
- Защита от двойной отправки: у каждого вывода срок подписи, статус проверяется по блокчейну.
- Обмен и котировки через модули в `chains/` (Node.js): USDT, Bitcoin, комиссии свопа.
- **Mini App** с интерфейсом кошелька.
- SQLite-схема в `src/schema.sql`, тесты запускаются перед каждой сборкой.

<a id="start"></a>

## <a><img src="docs/readme/terminal.svg" width="35" alt="" align="absmiddle"></a>Запуск (Linux / Termux)

```sh
bash start.sh   # npm ci в chains/, cargo test, cargo build, запуск
```

При первом запуске бот спросит токен из @BotFather. Ключ кошелька (`master.key`) создаётся локально и **никогда не должен попадать в git**: без него средства пользователей не восстановить.

<details>
<summary>Баннер проекта</summary>

<p align="center"><img src="assets/main-menu.png" width="720" alt="GRAM Wallet Bot"></p>

</details>

---

<p align="center">
  <a href="https://t.me/cunemu"><img src="docs/readme/dm-mint.svg" alt="Написать в Telegram" width="222"></a>
</p>

[Портфолио severom](https://github.com/rnsnwk-afk) · [Лицензия](LICENSE)
