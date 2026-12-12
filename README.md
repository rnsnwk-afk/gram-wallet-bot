<div align="center">

# GRAM Wallet Bot

**Кошелёк GRAM и USDT (TON) в Telegram на Rust с Mini App**

![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)
![Node.js](https://img.shields.io/badge/Node.js-339933?logo=nodedotjs&logoColor=white)
![TON](https://img.shields.io/badge/TON-0098EA)
![SQLite](https://img.shields.io/badge/SQLite-003B57?logo=sqlite&logoColor=white)
![License: MIT](https://img.shields.io/badge/license-MIT-green)

</div>

<p align="center"><img src="assets/main-menu.png" width="720" alt="GRAM Wallet Bot"></p>

## О проекте

Кастодиальный кошелёк в Telegram на **Rust**: каждый Telegram ID получает свой постоянный адрес TON Wallet V4R2.

- Баланс **GRAM** и **USDT** (jetton) в сети TON, пополнение, вывод на любой адрес с подтверждением.
- Защита от двойной отправки: у каждого вывода срок подписи, статус проверяется по блокчейну.
- Обмен и котировки через модули в `chains/` (Node.js): USDT, Bitcoin, комиссии свопа.
- **Mini App** с интерфейсом кошелька.
- SQLite-схема в `src/schema.sql`, тесты запускаются перед каждой сборкой.

## Запуск (Linux / Termux)

```sh
bash start.sh   # npm ci в chains/, cargo test, cargo build, запуск
```

При первом запуске бот спросит токен из @BotFather. Ключ кошелька (`master.key`) создаётся локально и **никогда не должен попадать в git**: без него средства пользователей не восстановить.

---

<p align="center">Автор: <b>severom</b> · нужен похожий бот? Пишите в Telegram <a href="https://t.me/cunemu"><b>@cunemu</b></a></p>
