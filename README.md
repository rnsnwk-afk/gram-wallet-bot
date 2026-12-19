<p align="center">
  <a id="top"></a>
  <picture>
    <source media="(max-width: 576px) and (prefers-color-scheme: light)" srcset="docs/readme/compact-light.svg">
    <source media="(max-width: 576px)" srcset="docs/readme/compact.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/readme/cover-light.svg">
    <img src="docs/readme/cover.svg" alt="GRAM Wallet Bot — Кошелёк для GRAM и USDT" width="100%">
  </picture>
</p>

<p align="center">
  <a href="#start"><img src="docs/readme/start-mint.svg" alt="Запуск" width="112"></a> &nbsp;
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/archive/refs/heads/main.zip"><img src="docs/readme/zip.svg" alt="Скачать ZIP" width="147"></a> &nbsp;
  <a href="https://rnsnwk-afk.github.io/gram-wallet-bot/"><img src="docs/showcase/site.svg" alt="Обзор" width="115"></a>
</p>

<p align="center"><strong>Кошелёк GRAM и USDT (TON) в Telegram на Rust с Mini App</strong></p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/Node.js-339933?logo=nodedotjs&logoColor=white" alt="Node.js">
  <img src="https://img.shields.io/badge/TON-0098EA?logo=ton&logoColor=white" alt="TON">
  <img src="https://img.shields.io/badge/SQLite-003B57?logo=sqlite&logoColor=white" alt="SQLite">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-View_and_Reference-lightgrey" alt="View and Reference License"></a>
</p>

<p align="center">
  <a href="#stats">Статистика</a> · <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/discussions">Обсуждения</a> · <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/releases">Релизы</a>
</p>

<p align="center">
  <a href="https://rnsnwk-afk.github.io/gram-wallet-bot/#flow"><picture><source media="(prefers-color-scheme: light)" srcset="docs/showcase/demo-light.svg"><img src="docs/showcase/demo.svg" alt="Кошелёк → Перевод → История" width="100%"></picture></a>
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

<p align="center">
  <img src="docs/showcase/line.svg" alt="" width="100%">
</p>

<a id="stats"></a>

<details>
<summary><strong>Статистика проекта · языки, коммиты и календарь</strong></summary>

<p align="center">
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/stargazers"><img src="https://img.shields.io/github/stars/rnsnwk-afk/gram-wallet-bot?style=flat&amp;label=%D0%B7%D0%B2%D1%91%D0%B7%D0%B4%D1%8B&amp;labelColor=202E3D&amp;color=62edbc" alt="Звёзды GitHub"></a>
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/forks"><img src="https://img.shields.io/github/forks/rnsnwk-afk/gram-wallet-bot?style=flat&amp;label=%D1%84%D0%BE%D1%80%D0%BA%D0%B8&amp;labelColor=202E3D&amp;color=62edbc" alt="Форки GitHub"></a>
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/commits/main/"><img src="https://img.shields.io/github/last-commit/rnsnwk-afk/gram-wallet-bot/main?style=flat&amp;label=%D0%BA%D0%BE%D0%BC%D0%BC%D0%B8%D1%82&amp;labelColor=202E3D&amp;color=62edbc" alt="Последнее изменение в main"></a>
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/tree/main"><img src="https://img.shields.io/github/repo-size/rnsnwk-afk/gram-wallet-bot?style=flat&amp;label=%D1%80%D0%B0%D0%B7%D0%BC%D0%B5%D1%80&amp;labelColor=202E3D&amp;color=62edbc" alt="Размер репозитория"></a>
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/releases"><img src="https://img.shields.io/github/downloads/rnsnwk-afk/gram-wallet-bot/total?style=flat&amp;label=%D0%B7%D0%B0%D0%B3%D1%80%D1%83%D0%B7%D0%BA%D0%B8&amp;labelColor=202E3D&amp;color=62edbc" alt="Загрузки вложений релизов"></a>
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/actions"><img src="https://github.com/rnsnwk-afk/gram-wallet-bot/actions/workflows/pages/pages-build-deployment/badge.svg" alt="Публикация сайта"></a>
</p>

<p align="center">
  <a href="https://rnsnwk-afk.github.io/gram-wallet-bot/#stats"><picture><source media="(prefers-color-scheme: light)" srcset="docs/showcase/chart-light.svg"><img src="docs/showcase/chart.svg" alt="6 коммитов в main. Языки проекта — Rust, JavaScript, Python, TypeScript, CSS, Shell" width="100%"></picture></a>
</p>

<p align="center">
  <a href="https://rnsnwk-afk.github.io/gram-wallet-bot/#stats"><picture><source media="(prefers-color-scheme: light)" srcset="docs/showcase/grid-light.svg"><img src="docs/showcase/grid.svg" alt="Календарь активности. Активных дней — 2, рекорд подряд — 1" width="100%"></picture></a>
</p>

<p align="center">
  <a href="https://rnsnwk-afk.github.io/gram-wallet-bot/#stats"><picture><source media="(prefers-color-scheme: light)" srcset="docs/showcase/events-light.svg"><img src="docs/showcase/events.svg" alt="Коммиты за последние 30 дней — 6" width="100%"></picture></a>
</p>

<p align="center">
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/tree/main"><picture><source media="(prefers-color-scheme: light)" srcset="docs/showcase/terminal-light.svg"><img src="docs/showcase/terminal.svg" alt="Клонировать gram-wallet-bot через Git" width="100%"></picture></a>
</p>

Данные на 19 декабря 2026 г. Учтены коммиты в [основной ветке](https://github.com/rnsnwk-afk/gram-wallet-bot/commits/main/). Доли языков рассчитаны по объёму кода в GitHub Linguist.

<p align="center">
  <a href="https://rnsnwk-afk.github.io/gram-wallet-bot/#stats">Статистика на сайте</a> · <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/activity">Активность</a> · <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/actions">Сборки</a> · <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/releases">Релизы</a>
</p>

</details>

<p align="center">
  <a href="https://rnsnwk-afk.github.io/rnsnwk-afk/"><picture><source media="(prefers-color-scheme: light)" srcset="docs/showcase/chase-light.svg"><img src="docs/showcase/chase.svg" alt="Все проекты severom" width="100%"></picture></a>
</p>

<p align="center">
  <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/discussions"><img src="docs/showcase/discuss.svg" alt="Обсудить" width="133"></a> &nbsp; <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/releases/tag/showcase-2026.12"><img src="docs/showcase/assets.svg" alt="Оформление" width="161"></a>
</p>

<p align="center">
  <a href="https://rnsnwk-afk.github.io/rnsnwk-afk/">Портфолио</a> · <a href="https://github.com/rnsnwk-afk/gram-wallet-bot/releases">Релизы</a> · <a href="LICENSE">Лицензия</a> · <a href="docs/showcase/README.md">Об оформлении</a>
</p>

<p align="center">
  <a href="#top"><picture><source media="(prefers-color-scheme: light)" srcset="docs/showcase/footer-light.svg"><img src="docs/showcase/footer.svg" alt="Наверх" width="100%"></picture></a>
</p>
