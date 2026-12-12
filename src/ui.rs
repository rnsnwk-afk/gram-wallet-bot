use crate::chains::Network;
use serde_json::{json, Value};

pub enum View {
    MainMenu,
    Wallet { balance: Option<String>, note: &'static str },
    DepositAssets,
    SwapDirection,
    SwapAmount { from: &'static str, to: &'static str },
    SwapQuote(String),
    Check { amount: String, status: &'static str, actions: Vec<(&'static str, String)> },
    Invoice { amount: String, status: &'static str, action: Option<(&'static str, String)> },
    PaymentDraft { kind: &'static str, amount: String },
    Networks { withdrawal: bool },
    Receive { network: Network, asset: &'static str, address: String, balance: Option<String> },
    Asset,
    Amount { asset: &'static str, network: Network },
    Recipient { amount: String, network: Network },
    Review { id: i64, amount: String, address: String, asset: &'static str, network: Network },
    History(String),
    Transfer(String),
    Help,
}

pub struct Screen {
    pub view: View,
    pub error: Option<String>,
}

impl From<View> for Screen {
    fn from(view: View) -> Self { Self { view, error: None } }
}

pub fn render(screen: Screen) -> (String, Value) {
    let home = button("‹ Кошелёк", "/wallet");
    let back = button("‹ Назад", "Назад");
    let subtitle = match &screen.view {
        View::Wallet { .. } => "TON Mainnet",
        View::Receive { network, .. } | View::Amount { network, .. } | View::Recipient { network, .. }
        | View::Review { network, .. } => network.title(),
        _ => "Mainnet",
    };
    let (title, body, buttons) = match screen.view {
        View::MainMenu => ("Главное меню", String::new(), json!([
            [mini_app_button("Кошелёк", "/wallet", false), mini_app_button("Обмен", "/swap", true)]
        ])),
        View::Wallet { balance, note } => {
            let balance = balance.unwrap_or_else(|| "GRAM   —\nUSDT   —".into());
            let text = format!("<pre>{}</pre>{}", escape(&balance),
                if note.is_empty() { String::new() } else { format!("\n<i>{}</i>", escape(note)) });
            ("Кошелёк", text, json!([
                [button("Пополнить", "/deposit"), button("Вывести", "/withdraw")],
                [button("Операции", "/history"), button("↻ Баланс", "/balance")],
                [button("‹ Главное меню", "/start")]
            ]))
        }
        View::DepositAssets => ("Пополнить", "Выбери валюту.".into(), json!([
            [button("BTC", "receive:bitcoin"), button("ETH", "receive:ethereum"), button("SOL", "receive:solana")],
            [button("TRX", "receive:tron"), button("GRAM", "receive:ton"), button("USDT", "receive:usdt")],
            [button("BNB", "receive:bsc"), button("AVAX", "receive:avalanche")],
                [button("CELO", "receive:celo"), button("KAIA", "receive:kaia")],
                [button("KAVA", "receive:kava")],
                [button("POL", "receive:polygon")],
                [button("BERA", "receive:berachain")],
                [button("SEI", "receive:sei")],
                [button("XPL", "receive:plasma")],
                [home]
        ])),
        View::Networks { withdrawal } => {
            let prefix = if withdrawal { "withdraw" } else { "receive-usdt" };
            let network = |title, id| button(title, &format!("{prefix}:{id}"));
            let back = if withdrawal { back } else { button("‹ Валюты", "/deposit") };
            ("Сеть USDT", "Выбери сеть отправителя.".into(), json!([
                [network("TON", "ton")],
                [network("TRON · TRC20", "tron"), network("Ethereum · ERC20", "ethereum")],
                [network("Solana · SPL", "solana")],
                [network("BNB Smart Chain (BEP-20)", "bsc"), network("Avalanche C-Chain", "avalanche")],
                [network("Celo", "celo"), network("Kaia", "kaia")],
                [network("Kava EVM", "kava")],
                [network("Polygon PoS · USDT0", "polygon")],
                [network("Berachain · USDT0", "berachain")],
                [network("Sei EVM · USDT0", "sei")],
                [network("Plasma · USDT0", "plasma")],
                [back, home]
            ]))
        }
        View::Receive { network, asset, address, balance } => {
            let balance = balance.map_or_else(String::new, |amount| format!("\nБаланс: <b>{}</b>", escape(&amount)));
            let variant = if network == Network::Bsc && asset == "USDT" { " · Binance-Peg" } else if asset == "USDT" && matches!(network, Network::Polygon | Network::Berachain | Network::Sei | Network::Plasma) { " · USDT0" } else { "" };
            let text = format!("Валюта: <b>{asset}{variant}</b>\nСеть отправления: <b>{}</b>{balance}\n\n<code>{}</code>",
                network.title(), escape(&address));
            let back = if asset == "USDT" { button("‹ Сети", "receive:usdt") } else { button("‹ Валюты", "/deposit") };
            ("Пополнить", text, json!([
                [{"text": "Копировать адрес", "copy_text": {"text": address}, "icon_custom_emoji_id": "6034969813032374911"}],
                [back, home]
            ]))
        }
        View::SwapDirection => ("Курс обмена", "Выбери направление обмена в сети TON.".into(), json!([
            [button("GRAM → USDT", "swap:gram"), button("USDT → GRAM", "swap:usdt")], [home]
        ])),
        View::SwapAmount { from, to } => ("Курс обмена", format!("<b>{from} → {to}</b>\n\nВведи сумму в {from}."),
            json!([[button("‹ Направление", "/swap"), home]])),
        View::SwapQuote(quote) => ("Котировка обмена", escape(&quote),
            json!([[button("Новый расчёт", "/swap"), home]])),
        View::Check { amount, status, actions } => {
            let body = format!("Сумма: <b>{} USDT</b>\nСеть: <b>TON</b>\nСтатус: {}", escape(&amount), status);
            let mut rows: Vec<Vec<Value>> = actions.into_iter().map(|(label, action)| vec![button(label, &action)]).collect();
            rows.push(vec![home]);
            ("Чек AstralWallet", body, json!(rows))
        }
        View::Invoice { amount, status, action } => {
            let body = format!("Сумма: <b>{} USDT</b>\nСеть: <b>TON</b>\nСтатус: {}", escape(&amount), status);
            let rows = if let Some((label, action)) = action {
                json!([[button(label, &action)], [home]])
            } else {
                json!([[home]])
            };
            ("Счёт AstralWallet", body, rows)
        }
        View::PaymentDraft { kind, amount } => (kind, format!(
            "Сумма: <b>{} USDT</b>\nСеть: <b>TON</b>\n\nЧерновик. Оплата и получение средств пока недоступны.",
            escape(&amount)), json!([[home]])),
        View::Asset => ("Вывести", "<i>1 из 3 · Валюта</i>\n\nВыбери, что отправить.".into(),
            json!([
                [button("BTC", "BTC"), button("ETH", "ETH"), button("SOL", "SOL")],
                [button("TRX", "TRX"), button("GRAM", "GRAM"), button("USDT", "USDT")], [button("BNB", "BNB"), button("AVAX", "AVAX")],
                [button("CELO", "CELO"), button("KAIA", "KAIA")],
                [button("KAVA", "KAVA")],
                [button("POL", "POL")],
                [button("BERA", "BERA")],
                [button("SEI", "SEI")],
                [button("XPL", "XPL")],
                [home]
            ])),
        View::Amount { asset, network } => ("Вывести", format!("<i>2 из 3 · Сумма</i>\n\nВведи сумму в <b>{asset}</b>, например <code>1,25</code>.\nСеть: <b>{}</b>", network.title()),
            json!([[back, home]])),
        View::Recipient { amount, network } => ("Вывести", format!("<i>3 из 3 · Получатель</i>\n\nСумма: <b>{}</b>\nВставь адрес получателя в сети <b>{}</b>.", escape(&amount), network.title()),
            json!([[back, home]])),
        View::Review { id, amount, address, asset, network } => {
            let text = format!("Сеть: <b>{}</b>\nСумма: <b>{}</b>\nПолучатель:\n<code>{}</code>\n\n<i>Комиссия сети оплачивается в {}.</i>",
                network.title(), escape(&amount), escape(&address), network.fee_coin());
            ("Проверь перевод", text, json!([
                [button(&format!("Отправить {asset}"), &format!("/confirm_{id}"))],
                [button("Отменить", &format!("/cancel_{id}")), home]
            ]))
        }
        View::History(entries) => ("Операции", escape(&entries), json!([
            [button("Последний вывод", "/status")], [home]
        ])),
        View::Transfer(status) => ("Статус перевода", escape(&status), json!([
            [button("↻ Проверить статус", "/status"), button("Операции", "/history")], [home]
        ])),
        View::Help => ("Как пользоваться", "Получи адрес через «Пополнить». Для перевода открой «Вывести». История выводов доступна в разделе «Операции».".into(),
            json!([[home]])),
    };
    let body = if body.is_empty() { body } else { format!("\n\n{body}") };
    let error = screen.error.map_or_else(String::new, |text| format!("\n\n<b>Не получилось</b>\n{}", escape(&text)));
    let text = format!("<b>{title}</b>\n<i>{subtitle}</i>{body}{error}");
    (text, json!({"inline_keyboard": buttons}))
}

fn mini_app_button(title: &str, action: &str, swap: bool) -> Value {
    let mut button = button(title, action);
    let read_url = |name| std::env::var(name).ok()
        .and_then(|value| reqwest::Url::parse(value.trim()).ok())
        .filter(|url| url.scheme() == "https" && url.host_str().is_some()
            && url.username().is_empty() && url.password().is_none());
    let configured = if swap { read_url("ASTRAL_SWAP_WEB_APP_URL") } else { None };
    let url = configured.or_else(|| {
        let mut url = read_url("ASTRAL_MINI_APP_URL")?;
        if swap { url.query_pairs_mut().append_pair("screen", "swap"); }
        Some(url)
    });
    if let Some(url) = url {
        button.as_object_mut().unwrap().remove("callback_data");
        button["web_app"] = json!({"url": url.as_str()});
    }
    button
}

fn button(text: &str, action: &str) -> Value {
    let emoji = match action {
        "/wallet" => Some("5769126056262898415"),
        "/start" => Some("6035130900075777681"),
        "/deposit" => Some("6039400853482246862"),
        "/withdraw" => Some("6039573425268201570"),
        "/history" => Some("5766994197705921104"),
        "/swap" => Some("5893316448670978477"),
        "/balance" | "/status" => Some("5767310088255576068"),
        "Назад" => Some("5960671702059848143"),
        "BTC" | "receive:bitcoin" => Some("5409133571233319295"),
        "ETH" | "receive:ethereum" | "receive-usdt:ethereum" | "withdraw:ethereum" => Some("5406930321729948822"),
        "GRAM" | "receive:ton" | "receive-usdt:ton" | "withdraw:ton" => Some("5406976471153545018"),
        "USDT" | "receive:usdt" => Some("5406841020769936275"),
        "TRX" | "receive:tron" | "receive-usdt:tron" | "withdraw:tron" => Some("5406978786140918829"),
        "SOL" | "receive:solana" | "receive-usdt:solana" | "withdraw:solana" => Some("5407016676342401484"),
        _ if action.starts_with("/confirm_") => Some("5774022692642492953"),
        _ if action.starts_with("/cancel_") => Some("6030757850274336631"),
        _ => None,
    };
    let mut button = json!({"text": text, "callback_data": action});
    if let Some(emoji) = emoji { button["icon_custom_emoji_id"] = json!(emoji); }
    button
}

pub fn remove_custom_icons(markup: &mut Value) -> bool {
    let mut removed = false;
    if let Some(rows) = markup["inline_keyboard"].as_array_mut() {
        for row in rows.iter_mut().filter_map(Value::as_array_mut) {
            for button in row.iter_mut().filter_map(Value::as_object_mut) {
                removed |= button.remove("icon_custom_emoji_id").is_some();
            }
        }
    }
    removed
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
