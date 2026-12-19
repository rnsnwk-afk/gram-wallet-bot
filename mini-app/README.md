# AstralWallet Mini App

Веб-интерфейс и API работают в одном процессе с Telegram-ботом. Кошельки, база и ключи остаются в каталоге данных бота. API принимает только подписанный Telegram `initData` и привязывает операции к Telegram ID из подписи.

## Публикация

1. Запусти бота через `bash start.sh`. HTTP по умолчанию слушает `127.0.0.1:8787`.
2. Настрой доверенный HTTPS-прокси к этому адресу. Прокси должен передавать `X-Telegram-Init-Data` и исключать этот заголовок из журналов. Он обслуживает и интерфейс, и `/api/*` под одним доменом.
3. Запиши HTTPS-адрес с завершающим переводом строки в `data-mainnet/mini-app-url` или передай его через `ASTRAL_MINI_APP_URL`, затем перезапусти бота. «Обмен» откроет тот же Mini App на экране котировки.
4. Открой приложение через кнопку в личном чате с ботом. Прямое открытие в обычном браузере покажет оболочку до проверки Telegram-сессии.

Для вывода Mini App проверяет реквизиты и выдаёт одноразовую ссылку на подтверждение в боте. Чеки и счета отправляются через меню Telegram, а активация и оплата проходят в личном чате. Обмен сейчас рассчитывает котировку, как и в боте.

## Motion catalogue

Open **Галерея анимаций** in the Mini App footer, or navigate to `/motion`.
All 86 entries are listed in [the inventory](dist/motion/inventory.json) with their
original authors, categories, upstream links, and local preview paths. Open a
component to load it, use **Заново** to remount it, and close it to release its
resources.

- Native previews use the 54 standalone HTML exports from DesignBookmark.
  The gallery supplies local images, theme tokens, and reduced-motion overrides.
- The remaining 32 exports use React and Motion inside the preview frame only.
  That includes DesignBookmark's native React command button. The wallet ships
  no React bundle.
- The wallet adapts Segmented Control for filters, Copy Button for clipboard
  feedback, and Loading to Success for form results. These are driven by actual
  wallet state. Gallery checkout, authentication, and recording examples use
  local preview state.
- The preview frame uses a sandbox without same-origin or top navigation
  privileges. A restrictive CSP blocks form navigation and external network
  access. The copy preview asks its parent to copy one fixed sample string.

### Build and attribution

From `mini-app/motion-react`, run `npm ci` then `npm run build` to rebuild
the on-demand JavaScript and CSS bundles. The Rust Mini App serves them from
`mini-app/dist/motion`.

The component code comes from [DesignBookmark Motion](https://designbookmark.com/motion)
and the upstream components credited in the inventory. Original attribution
headers are retained. See the [Kokonut UI](motion-react/src/vendor/licenses/kokonut.txt)
and [SmoothUI](motion-react/src/vendor/licenses/smoothui.txt) MIT licenses.
