mod mini_app;
mod inline_payments;
mod chains;
mod ui;
use chains::Network;
mod wallet;
use ui::{Screen, View};
use anyhow::{anyhow, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use fs2::FileExt;
use reqwest::blocking::Client;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashMap, env, fs::{self, File, OpenOptions}, io::{Read, Write}, os::unix::fs::OpenOptionsExt,
    path::Path, sync::{Arc, Mutex, mpsc}, thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use tonlib_core::{cell::{BagOfCells, CellBuilder}, types::TonAddress};

const RESERVE: i64 = 50_000_000;
const USDT_MASTER: &str = "EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs";
const JETTON_GAS: u64 = 100_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asset { Gram, Usdt, Btc, Eth, Sol, Trx, Bnb, Avax, Celo, Kaia, Kava, Pol, Bera, Sei, Xpl }

impl Asset {
    fn parse(symbol: &str) -> Option<Self> {
        match symbol {
            "GRAM" => Some(Self::Gram), "USDT" => Some(Self::Usdt), "BTC" => Some(Self::Btc),
            "BNB" => Some(Self::Bnb),
            "AVAX" => Some(Self::Avax), "CELO" => Some(Self::Celo),
            "KAIA" => Some(Self::Kaia), "KAVA" => Some(Self::Kava),
            "POL" => Some(Self::Pol),
            "BERA" => Some(Self::Bera),
            "SEI" => Some(Self::Sei),
            "XPL" => Some(Self::Xpl),
            "ETH" => Some(Self::Eth), "SOL" => Some(Self::Sol), "TRX" => Some(Self::Trx), _ => None,
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Gram => "GRAM", Self::Usdt => "USDT", Self::Btc => "BTC",
            Self::Bnb => "BNB",
            Self::Avax => "AVAX", Self::Celo => "CELO",
            Self::Kaia => "KAIA", Self::Kava => "KAVA",
            Self::Pol => "POL",
            Self::Bera => "BERA",
            Self::Sei => "SEI",
            Self::Xpl => "XPL",
            Self::Eth => "ETH", Self::Sol => "SOL", Self::Trx => "TRX",
        }
    }

    fn decimals(self) -> usize {
        match self {
            Self::Bnb | Self::Avax | Self::Celo | Self::Kaia | Self::Kava | Self::Pol | Self::Bera | Self::Sei | Self::Xpl | Self::Gram | Self::Eth | Self::Sol => 9,
            Self::Usdt | Self::Trx => 6,
            Self::Btc => 8,
        }
    }

    fn network(self) -> Option<Network> {
        match self {
            Self::Gram => Some(Network::Ton), Self::Btc => Some(Network::Bitcoin),
            Self::Bnb => Some(Network::Bsc),
            Self::Avax => Some(Network::Avalanche), Self::Celo => Some(Network::Celo),
            Self::Kaia => Some(Network::Kaia), Self::Kava => Some(Network::Kava),
            Self::Pol => Some(Network::Polygon),
            Self::Bera => Some(Network::Berachain),
            Self::Sei => Some(Network::Sei),
            Self::Xpl => Some(Network::Plasma),
            Self::Eth => Some(Network::Ethereum), Self::Sol => Some(Network::Solana),
            Self::Trx => Some(Network::Tron), Self::Usdt => None,
        }
    }

    fn supports(self, network: Network) -> bool {
        self.network().map_or(network != Network::Bitcoin, |native| native == network)
    }

    fn unit(self) -> i64 { 10i64.pow(self.decimals() as u32) }
}

fn amount_units(s: &str, asset: Asset) -> Result<i64> {
    let digits = asset.decimals();
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    ensure!(!whole.is_empty() && whole.bytes().all(|c| c.is_ascii_digit()) && frac.len() <= digits && frac.bytes().all(|c| c.is_ascii_digit()), "Неверная сумма");
    let fraction = format!("{frac:0<digits$}").parse::<i64>()?;
    whole.parse::<i64>()?.checked_mul(asset.unit()).and_then(|v| v.checked_add(fraction)).context("Сумма слишком велика")
}
fn display(n: i64, asset: Asset) -> String {
    let digits = asset.decimals();
    let unit = asset.unit();
    format!("{}.{:0digits$}", n / unit, n % unit).trim_end_matches('0').trim_end_matches('.').to_owned()
}
fn now() -> Result<u32> { Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs().try_into()?) }

#[derive(Clone)]
struct Api {
    client: Client,
    token: String,
    rpc_key: String,
    next_rpc: Arc<Mutex<Option<Instant>>>,
}
impl Api {
    fn pace_rpc(&self) {
        if !self.rpc_key.is_empty() { return; }
        let mut next = self.next_rpc.lock().unwrap();
        if let Some(wait) = next.and_then(|time| time.checked_duration_since(Instant::now())) {
            thread::sleep(wait);
        }
        *next = Some(Instant::now() + Duration::from_millis(1100));
    }

    fn call(&self, method: &str, mut args: Value, rpc: bool) -> Result<Value> {
        let request = if rpc {
            self.pace_rpc();
            let req = self.client.post(format!("https://toncenter.com/api/v2/{method}"));
            if self.rpc_key.is_empty() { req } else { req.header("X-API-Key",&self.rpc_key) }
        } else {
            self.client.post(format!("https://api.telegram.org/bot{}/{method}",self.token))
        };
        let request = if method == "getUpdates" { request } else { request.timeout(Duration::from_secs(5)) };
        let reply: Value = request.json(&args).send().map_err(|_| anyhow!("Нет связи с API."))?
            .json().map_err(|_| anyhow!("Некорректный ответ API."))?;
        if matches!(method, "editMessageText" | "editMessageCaption") && reply["description"].as_str().is_some_and(|text| text.starts_with("Bad Request: message is not modified")) {
            return Ok(Value::Null);
        }
        if emoji_rejected(&reply) && ui::remove_custom_icons(&mut args["reply_markup"]) {
            return self.call(method, args, rpc);
        }
        ensure!(reply["ok"] == true,"Метод {method} временно недоступен.");
        Ok(reply["result"].clone())
    }
    fn send_banner(&self, uid: i64, caption: String, mut markup: Value) -> Result<Value> {
        use reqwest::blocking::multipart::{Form, Part};
        let photo = Part::bytes(include_bytes!("../assets/main-menu.png").as_slice())
            .file_name("astral-wallet.png").mime_str("image/png")?;
        let form = Form::new().text("chat_id", uid.to_string()).text("caption", caption.clone())
            .text("parse_mode", "HTML").text("reply_markup", markup.to_string()).part("photo", photo);
        let uri = format!("https://api.telegram.org/bot{}/sendPhoto", self.token);
        let data: Value = self.client.post(uri).timeout(Duration::from_secs(10)).multipart(form)
            .send().map_err(|_| anyhow!("Не удалось отправить баннер в Telegram."))?
            .json().map_err(|_| anyhow!("Telegram вернул некорректный ответ на баннер."))?;
        if emoji_rejected(&data) && ui::remove_custom_icons(&mut markup) {
            return self.send_banner(uid, caption, markup);
        }
        ensure!(data["ok"] == true, "Telegram не принял баннер.");
        Ok(data["result"].clone())
    }

    fn upload_check_banner(&self, chat: i64, amount: i64) -> Result<String> {
        use reqwest::blocking::multipart::{Form, Part};
        let output = std::process::Command::new("python3")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tools/check_banner.py"))
            .arg(display(amount, Asset::Usdt))
            .output().context("Не удалось запустить генератор карточек.")?;
        ensure!(output.status.success() && !output.stdout.is_empty(), "Не удалось нарисовать чек.");
        let photo = Part::bytes(output.stdout).file_name("astral-check.jpg").mime_str("image/jpeg")?;
        let form = Form::new().text("chat_id", chat.to_string()).text("disable_notification", "true").part("photo", photo);
        let uri = format!("https://api.telegram.org/bot{}/sendPhoto", self.token);
        let data: Value = self.client.post(uri).timeout(Duration::from_secs(6)).multipart(form)
            .send().map_err(|_| anyhow!("Не удалось загрузить баннер чека в Telegram."))?
            .json().context("Telegram вернул некорректный ответ на баннер чека.")?;
        data["result"]["photo"].as_array().and_then(|sizes| sizes.last())
            .and_then(|photo| photo["file_id"].as_str()).map(str::to_owned)
            .context("Telegram не принял баннер чека.")
    }

    fn indexed(&self, endpoint: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.pace_rpc();
        let mut request = self.client.get(format!("https://toncenter.com/api/v3/{endpoint}")).query(query).timeout(Duration::from_secs(5));
        if !self.rpc_key.is_empty() { request = request.header("X-API-Key", &self.rpc_key); }
        let response = request.send().context("Нет связи с индексатором TON.")?;
        ensure!(response.status().is_success(), "Индексатор TON временно недоступен.");
        response.json().context("Некорректный ответ индексатора TON.")
    }

    fn indexed_usdt_wallet(&self, owner: &TonAddress) -> Result<Option<(TonAddress, i64)>> {
        let owner_raw = owner.to_hex();
        let master: TonAddress = USDT_MASTER.parse()?;
        let data = self.indexed("jetton/wallets", &[("owner_address", &owner_raw), ("jetton_address", USDT_MASTER)])?;
        let rows = data["jetton_wallets"].as_array().context("Некорректный ответ о балансе USDT.")?;
        let Some(row) = rows.first() else { return Ok(None) };
        ensure!(rows.len() == 1 && address_is(&row["owner"], owner) && address_is(&row["jetton"], &master),
            "Не удалось однозначно определить кошелёк USDT.");
        let wallet = row["address"].as_str().context("Нет адреса кошелька USDT.")?.parse()?;
        let balance = integer(&row["balance"])?;
        ensure!(balance >= 0, "Некорректный баланс USDT.");
        Ok(Some((wallet, balance)))
    }

    fn usdt_wallet(&self, owner: &TonAddress) -> Result<Option<(TonAddress, i64)>> {
        let wallet = self.indexed_usdt_wallet(owner)?;
        if let Some((address, _)) = &wallet {
            self.verify_usdt_wallet(owner, address)?;
        }
        Ok(wallet)
    }

    fn verify_usdt_wallet(&self, owner: &TonAddress, wallet: &TonAddress) -> Result<()> {
        let slice = CellBuilder::new().store_address(owner)?.build()?;
        let boc = STANDARD.encode(BagOfCells::from_root(slice).serialize(false)?);
        let result = self.call("runGetMethod", json!({
            "address": USDT_MASTER, "method": "get_wallet_address", "stack": [["tvm.Slice", boc]]
        }), true)?;
        ensure!(integer(&result["exit_code"])? == 0, "Контракт USDT не вернул адрес кошелька.");
        let bytes = result["stack"][0][1]["bytes"].as_str().context("Некорректный адрес от контракта USDT.")?;
        let root = BagOfCells::parse_base64(bytes)?.single_root()?;
        ensure!(root.parser().load_address()? == *wallet, "Адрес кошелька не подтверждён контрактом USDT.");
        Ok(())
    }
    fn balances(&self, owner: &TonAddress, verified: &mut Option<(Instant, TonAddress)>) -> (String, bool) {
        let gram = self.info(&owner.to_base64_url_flags(true, false))
            .and_then(|info| integer(&info["balance"]));
        let usdt = self.indexed_usdt_wallet(owner).and_then(|wallet| {
            let Some((address, balance)) = wallet else { return Ok(0) };
            let recent = verified.as_ref().is_some_and(|(at, known)| {
                at.elapsed() < Duration::from_secs(60) && *known == address
            });
            if !recent {
                self.verify_usdt_wallet(owner, &address)?;
                *verified = Some((Instant::now(), address));
            }
            Ok(balance)
        });
        let complete = gram.is_ok() && usdt.is_ok();
        let format_balance = |result: Result<i64>, asset: Asset| match result {
            Ok(balance) => display(balance, asset),
            Err(error) => {
                eprintln!("Баланс {}: {error}", asset.symbol());
                "временно недоступен".into()
            }
        };
        (format!("GRAM   {}\nUSDT   {}", format_balance(gram, Asset::Gram), format_balance(usdt, Asset::Usdt)), complete)
    }

    fn info(&self, address: &str) -> Result<Value> {
        self.call("getWalletInformation",json!({"address":address}),true)
    }
}
fn emoji_rejected(response: &Value) -> bool {
    response["error_code"] == 400 && response["description"].as_str().is_some_and(|description| {
        let description = description.to_ascii_lowercase();
        description.contains("emoji") || description.contains("premium")
    })
}

fn integer(v: &Value) -> Result<i64> {
    v.as_i64().or_else(||v.as_str()?.parse().ok()).context("Ответ узла не содержит ожидаемого числа.")
}
fn master() -> Result<Vec<u8>> {
    if !Path::new("master.key").exists() {
        ensure!(!Path::new("wallets.sqlite").exists(),"Восстанови исходный master.key перед запуском.");
        let mut bytes=[0u8;32];
        File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        let mut f=OpenOptions::new().write(true).create_new(true).mode(0o600).open("master.key")?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        File::open(".")?.sync_all()?;
    }
    let key=fs::read("master.key")?;
    ensure!(key.len()==32,"Повреждён master.key. Восстанови резервную копию.");
    Ok(key)
}
fn address_is(value: &Value, expected: &TonAddress) -> bool {
    value.as_str().and_then(|text| text.parse::<TonAddress>().ok()).as_ref() == Some(expected)
}

struct ExchangeQuote {
    from: &'static str,
    to: &'static str,
    input: String,
    output: String,
    minimum: String,
    fee: String,
    network_budget: Option<String>,
}

impl ExchangeQuote {
    fn text(&self) -> String {
        let network = self.network_budget.as_deref().unwrap_or("зависит от маршрута");
        format!("Отдаёшь: {} {}\nОжидаешь: {} {}\nМинимум к получению: {} {}\nКомиссия AstralWallet 0,05%: {} {}\nСетевой резерв: {network}\n\nЭто расчёт. Отправка обмена ещё не включена.",
            self.input, self.from, self.output, self.to, self.minimum, self.to, self.fee, self.to)
    }
}

struct Job {network:Network,asset:Asset,id:i64,dest:String,amount:i64,state:String,seq:u32,expires:u32,boc:String,hash:String}
fn latest(db:&Connection,uid:i64)->Result<Option<Job>> {
    Ok(db.query_row("SELECT id,dest,amount,state,coalesce(seq,0),coalesce(expires,0),coalesce(boc,''),coalesce(body_hash,''),asset,network FROM withdrawals WHERE uid=? ORDER BY (state IN ('draft','signed')) DESC, rowid DESC LIMIT 1",[uid],|r|Ok(Job{
        network:Network::parse(&r.get::<_, String>(9)?).ok_or(rusqlite::Error::InvalidQuery)?,
        asset:Asset::parse(&r.get::<_, String>(8)?).ok_or(rusqlite::Error::InvalidQuery)?,
        id:r.get(0)?,dest:r.get(1)?,amount:r.get(2)?,state:r.get(3)?,seq:r.get(4)?,expires:r.get(5)?,boc:r.get(6)?,hash:r.get(7)?
    })).optional()?)
}
fn summary(j:&Job)->String {
    match j.state.as_str(){
        "draft"=>format!("Проверь перевод · TON Mainnet\n\nСумма: {} {}\nПолучатель:\n{}\n\nКомиссия оплачивается в GRAM.",display(j.amount,j.asset),j.asset.symbol(),j.dest),
        "sent"=>format!("Кошелёк отправил {} {} на {}.",display(j.amount,j.asset),j.asset.symbol(),j.dest),
        "failed"=>"Сеть обработала запрос без ожидаемого перевода. Проверь баланс и комиссию.".into(),
        "expired"=>"Время отправки истекло. Можно создать новую заявку.".into(),
        "cancelled"=>"Заявка отменена.".into(),
        _=>"Перевод подписан. Проверить отправку можно в истории.".into(),
    }
}
fn seqno(info:&Value)->Result<(u32,bool)> {
    match info["account_state"].as_str() {
        Some("uninitialized")|Some("uninit")=>Ok((0,true)),
        Some("active")=>Ok((integer(&info["seqno"])?.try_into()?,false)),
        _=>Err(anyhow!("Состояние кошелька пока не позволяет отправить перевод."))
    }
}
fn usdt_outcome(actions: &Value, tx_hash: &str, source: &TonAddress, destination: &TonAddress, job: &Job) -> Result<Option<bool>> {
    let master: TonAddress = USDT_MASTER.parse()?;
    let rows = actions["actions"].as_array().context("Некорректная история USDT.")?;
    Ok(rows.iter().find_map(|action| {
        let details = &action["details"];
        let linked = action["transactions"].as_array().is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(tx_hash)));
        (linked && action["type"] == "jetton_transfer" && action["finality"] == "finalized"
            && address_is(&details["asset"], &master)
            && address_is(&details["sender"], source) && address_is(&details["receiver"], destination)
            && integer(&details["query_id"]).ok() == Some(job.id)
            && integer(&details["amount"]).ok() == Some(job.amount))
            .then(|| action["success"].as_bool()).flatten()
    }))
}

fn pending(source: &str) -> String {
    format!("Перевод проверяется в сети. Обнови статус через несколько секунд.\nhttps://tonviewer.com/{source}")
}

fn reconcile(db:&Connection, api:&Api, uid:i64, source:&str, mut job:Job)->Result<String> {
    if job.state!="signed" {return Ok(summary(&job))}
    let rows=api.call("getTransactions",json!({"address":source,"limit":64}),true)?;
    let entries=rows.as_array().context("Неверный ответ истории.")?;
    if let Some(tx)=entries.iter().find(|tx|tx["in_msg"]["body_hash"].as_str()==Some(job.hash.as_str())) {
        let expected=wallet::recipient(&job.dest)?.0;
        let sent = match job.asset {
            Asset::Gram => {
                let outs=tx["out_msgs"].as_array().context("Не удалось сверить исходящие сообщения.")?;
                outs.iter().any(|out| address_is(&out["destination"], &expected)
                    && integer(&out["value"]).ok()==Some(job.amount))
            }
            Asset::Usdt => {
                let tx_hash = tx["transaction_id"]["hash"].as_str().context("Нет идентификатора транзакции.")?;
                let actions = api.indexed("actions", &[("tx_hash", tx_hash), ("action_type", "jetton_transfer")])?;
                match usdt_outcome(&actions, tx_hash, &source.parse()?, &expected, &job)? {
                    Some(sent) => sent,
                    None if tx["out_msgs"].as_array().is_some_and(Vec::is_empty) => {
                        let indexed = api.indexed("transactions", &[("hash", tx_hash)])?;
                        let finalized = indexed["transactions"].as_array().is_some_and(|rows| rows.iter().any(|row| {
                            row["hash"] == tx_hash && row["finality"] == "finalized"
                                && row["out_msgs"].as_array().is_some_and(Vec::is_empty)
                        }));
                        if !finalized { return Ok(pending(source)); }
                        false
                    }
                    None => return Ok(pending(source)),
                }
            }
            _ => return Err(anyhow!("Эта валюта не используется в TON.")),
        };
        job.state=if sent {"sent"} else {"failed"}.into();
        db.execute("UPDATE withdrawals SET state=?,tx_hash=?,boc=NULL WHERE uid=? AND id=?",params![job.state,tx["transaction_id"]["hash"].as_str(),uid,job.id])?;
        return Ok(summary(&job))
    }
    let info=api.info(source)?;
    let (seq,_)=seqno(&info)?;
    if seq == job.seq {
        if now()? < job.expires {
            // Resubmit exactly the previously committed signed message.
            let _ = api.call("sendBoc", json!({"boc":job.boc}), true);
        } else {
            let current = api.call("getAddressInformation", json!({"address":source}), true)?;
            let previous_tx = &info["last_transaction_id"];
            let current_tx = &current["last_transaction_id"];
            let same_state = previous_tx["hash"].is_string()
                && previous_tx["hash"] == current_tx["hash"] && previous_tx["lt"] == current_tx["lt"];
            if same_state && integer(&current["sync_utime"]).unwrap_or(0) > i64::from(job.expires)+60 {
                job.state = "expired".into();
                db.execute("UPDATE withdrawals SET state='expired',boc=NULL WHERE uid=? AND id=?",
                    params![uid,job.id])?;
                return Ok(summary(&job));
            }
        }
    }
    Ok(pending(source))
}

fn job_view(job: &Job) -> View {
    if job.state == "draft" {
        View::Review {
            id: job.id,
            amount: format!("{} {}", display(job.amount, job.asset), job.asset.symbol()),
            address: job.dest.clone(),
            asset: job.asset.symbol(),
            network: job.network,
        }
    } else {
        View::Transfer(summary(job))
    }
}

fn wallet_view(balance: Option<String>, note: &'static str) -> View {
    View::Wallet { balance, note }
}

fn swap_amount_view(from: Asset) -> View {
    let to = if from == Asset::Gram { Asset::Usdt } else { Asset::Gram };
    View::SwapAmount { from: from.symbol(), to: to.symbol() }
}

enum WithdrawalStep {
    Asset,
    Network,
    Amount(Asset, Network),
    Address(Asset, Network, i64),
    SwapAmount(Asset),
}

#[derive(Clone, Copy)]
struct Panel { id: i64, banner: bool }

struct Bot {
    api: Api,
    db: Connection,
    master: Vec<u8>,
    bot_id: i64,
    withdrawal_steps: RefCell<HashMap<i64, WithdrawalStep>>,
    panels: RefCell<HashMap<i64, Panel>>,
}

impl Bot {
    fn send_reply(&self, uid: i64, screen: Screen, input: &str, callback: Option<Panel>) -> Result<()> {
        let banner = matches!(&screen.view, View::MainMenu);
        let (text, markup) = ui::render(screen);
        let panel = self.panels.borrow().get(&uid).copied();
        let previous = panel.or(callback);
        let start_command = callback.is_none() && input.split_whitespace().next() == Some("/start");
        if !start_command {
            if let Some(target) = previous.filter(|target| target.banner == banner) {
                let (method, args) = if banner {
                    ("editMessageCaption", json!({"chat_id":uid,"message_id":target.id,"caption":text,"reply_markup":markup,"parse_mode":"HTML"}))
                } else {
                    ("editMessageText", json!({"chat_id":uid,"message_id":target.id,"text":text,"reply_markup":markup,"parse_mode":"HTML",
                        "link_preview_options":{"is_disabled":true}}))
                };
                if self.api.call(method, args, false).is_ok() {
                    self.panels.borrow_mut().insert(uid, target);
                    return Ok(());
                }
            }
        }
        let sent = if banner {
            self.api.send_banner(uid, text, markup)?
        } else {
            self.api.call("sendMessage", json!({
                "chat_id": uid, "text": text, "reply_markup": markup, "parse_mode": "HTML",
                "link_preview_options": {"is_disabled": true}
            }), false)?
        };
        self.panels.borrow_mut().insert(uid, Panel {id: integer(&sent["message_id"])?, banner});
        if let Some(target) = previous {
            let _ = self.api.call("editMessageReplyMarkup", json!({
                "chat_id": uid, "message_id": target.id, "reply_markup": {"inline_keyboard": []}
            }), false);
        }
        Ok(())
    }

    fn history(&self, uid: i64) -> Result<View> {
        let mut statement = self.db.prepare(
            "SELECT asset,amount,state,network FROM withdrawals WHERE uid=? ORDER BY id DESC LIMIT 8")?;
        let rows = statement.query_map([uid], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (symbol, amount, state, network) = row?;
            let network = Network::parse(&network).context("Неизвестная сеть в истории.")?;
            let asset = Asset::parse(&symbol).context("Неизвестная валюта в истории.")?;
            let label = match state.as_str() {
                "draft" => "ждёт подтверждения",
                "signed" => "проверяется",
                "sent" => "отправлен",
                "cancelled" => "отменён",
                "expired" => "истёк",
                "failed" => "не выполнен",
                _ => "статус неизвестен",
            };
            entries.push(format!("• {} {} · {label}{}", display(amount, asset), asset.symbol(),
                if network == Network::Ton { String::new() } else { format!(" · {}", network.title()) }));
        }
        if entries.is_empty() { entries.push("Выводов пока нет.".into()); }
        Ok(View::History(entries.join("\n")))
    }

    fn chain(&self, uid: i64, network: Network, asset: Asset, mut args: Value) -> Result<Value> {
        ensure!(asset.supports(network), "Валюта не поддерживается в этой сети.");
        args["asset"] = json!(asset.symbol());
        network.invoke(args, &self.master, self.bot_id, uid)
    }

    fn prepare_external(&self, uid: i64, job: &Job) -> Result<View> {
        let signed = self.chain(uid, job.network, job.asset, json!({
            "action":"prepare", "destination":job.dest, "amount":job.amount.to_string()
        }))?;
        let hash = signed["hash"].as_str().context("Подписанный перевод без идентификатора.")?;
        ensure!(signed["raw"].is_string() && !hash.is_empty(), "Некорректный подписанный перевод.");
        let changed = self.db.execute("UPDATE withdrawals SET state='signed',boc=?,body_hash=? WHERE uid=? AND id=? AND state='draft'",
            params![signed.to_string(),hash,uid,job.id])?;
        ensure!(changed == 1, "Заявка уже обработана.");
        let _ = self.chain(uid, job.network, job.asset, json!({"action":"broadcast","signed":signed}));
        Ok(View::Transfer(format!("Перевод подписан · {}\nПроверь статус через несколько секунд.", job.network.title())))
    }

    fn external_status(&self, uid: i64, job: &Job) -> Result<View> {
        if job.state != "signed" { return Ok(job_view(job)); }
        let signed: Value = serde_json::from_str(&job.boc)?;
        let status = self.chain(uid, job.network, job.asset, json!({
            "action":"status", "destination":job.dest, "amount":job.amount.to_string(), "signed":signed
        }))?;
        let state = status["state"].as_str().context("Сеть не вернула статус перевода.")?;
        if state == "pending" {
            let _ = self.chain(uid, job.network, job.asset, json!({"action":"broadcast","signed":signed}));
            return Ok(View::Transfer(format!("Ожидаем подтверждение · {}\nТранзакция: {}", job.network.title(), job.hash)));
        }
        ensure!(matches!(state, "sent" | "failed" | "expired"), "Неизвестный статус перевода.");
        self.db.execute("UPDATE withdrawals SET state=?,tx_hash=?,boc=NULL WHERE uid=? AND id=? AND state='signed'",
            params![state,job.hash,uid,job.id])?;
        let detail = match state { "sent" => "Вывод подтверждён", "failed" => "Вывод не выполнен", _ => "Срок отправки истёк" };
        Ok(View::Transfer(format!("{detail} · {}\nТранзакция: {}", job.network.title(), job.hash)))
    }

    fn draft(&self, uid: i64, id: i64, asset: Asset, network: Network, amount: i64, dest: &str, owner: &TonAddress) -> Result<View> {
        if let Some(job) = latest(&self.db, uid)? {
            if job.state == "draft" || job.state == "signed" || job.id >= id {
                return Ok(job_view(&job));
            }
        }
        ensure!(amount > 0 && amount.checked_add(RESERVE).is_some(), "Проверь сумму.");
        let destination = if network == Network::Ton {
            let (recipient, _) = wallet::recipient(dest)?;
            ensure!(recipient != *owner, "Укажи адрес другого кошелька.");
            dest.to_owned()
        } else {
            ensure!(asset.supports(network), "Валюта не поддерживается в этой сети.");
            let validated = self.chain(uid, network, asset, json!({"action":"validate","destination":dest}))?;
            let normalized = validated["address"].as_str().context("Не удалось проверить адрес.")?;
            let from = self.chain(uid, network, asset, json!({"action":"account"}))?;
            ensure!(from["address"] != normalized, "Укажи адрес другого кошелька.");
            normalized.to_owned()
        };
        self.db.execute("INSERT INTO withdrawals(uid,id,dest,amount,state,asset,network) VALUES(?,?,?,?,'draft',?,?)",
            params![uid,id,destination,amount,asset.symbol(),network.id()])?;
        Ok(job_view(&latest(&self.db, uid)?.context("Заявка не найдена.")?))
    }

    fn check_reserve(&self, creator: i64) -> Result<(i64, i64)> {
        Ok(self.db.query_row("SELECT COALESCE(SUM(amount),0),COUNT(*) FROM checks
            WHERE creator=? AND state='active' AND expires>=?", params![creator,now()?],
            |row| Ok((row.get(0)?, row.get(1)?)))?)
    }

    fn check_screen(&self, uid: i64, reference: &str) -> Result<View> {
        let check = inline_payments::open_check(&self.master, self.bot_id, reference)?;
        let row: Option<(String, i64)> = self.db.query_row(
            "SELECT state,slot FROM checks WHERE reference=?", [reference],
            |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        let mut actions = Vec::new();
        let status = match row {
            Some((state, slot)) if state == "signed" => {
                if let Some(job) = latest(&self.db, check.recipient)?.filter(|job| job.id == slot && job.state == "signed") {
                    let owner = wallet::wallet(&self.master, self.bot_id, check.recipient)?;
                    let source = owner.address.to_base64_url_flags(true, false);
                    let _ = reconcile(&self.db, &self.api, check.recipient, &source, job);
                }
                let state: String = self.db.query_row("SELECT state FROM withdrawals WHERE uid=? AND id=?",
                    params![check.recipient,slot], |row| row.get(0))?;
                match state.as_str() {
                    "sent" => "Погашен",
                    "failed" | "expired" => "Перевод не выполнен",
                    _ => {
                        actions.push(("Обновить статус", format!("s:{reference}")));
                        "Ожидает подтверждения в TON"
                    }
                }
            }
            Some((state, _)) if state == "cancelled" => "Отменён",
            _ if now()? > check.expires => "Срок действия истёк",
            Some(_) => {
                if uid == check.recipient {
                    actions.push(("Отменить чек", format!("x:{reference}")));
                } else {
                    actions.push(("Получить USDT", format!("r:{reference}")));
                }
                "Активен"
            }
            None => {
                if uid == check.recipient {
                    actions.push(("Зарезервировать USDT и активировать", format!("a:{reference}")));
                }
                "Ждёт активации создателем"
            }
        };
        Ok(View::Check {amount: display(check.amount, Asset::Usdt), status, actions})
    }

    fn check_action(&self, uid: i64, id: i64, action: &str, reference: &str) -> Result<View> {
        let check = inline_payments::open_check(&self.master, self.bot_id, reference)?;
        let creator = check.recipient;
        match action {
            "x" => {
                ensure!(uid == creator, "Отменить чек может только его создатель.");
                self.db.execute("UPDATE checks SET state='cancelled' WHERE reference=? AND state='active'", [reference])?;
            }
            "a" | "r" => {
                let activate = action == "a";
                ensure!((uid == creator) == activate,
                    if activate { "Активировать чек может только создатель." } else { "Получить собственный чек нельзя." });
                ensure!(now()? <= check.expires, "Срок действия чека истёк.");
                let row: Option<(String, i64)> = self.db.query_row(
                    "SELECT state,slot FROM checks WHERE reference=?", [reference],
                    |row| Ok((row.get(0)?,row.get(1)?))).optional()?;
                let slot = if activate {
                    if row.is_some() { return self.check_screen(uid, reference); }
                    id
                } else {
                    match row {
                        Some((state, slot)) if state == "active" => slot,
                        _ => return self.check_screen(uid, reference),
                    }
                };
                ensure!(!latest(&self.db, creator)?.is_some_and(|job| matches!(job.state.as_str(), "draft" | "signed")),
                    "У владельца чека есть незавершённый вывод. Повтори позже.");
                let owner = wallet::wallet(&self.master, self.bot_id, creator)?;
                let source = owner.address.to_base64_url_flags(true, false);
                let (reserved, count) = self.check_reserve(creator)?;
                let required = if activate { reserved.checked_add(check.amount).context("Сумма слишком велика.")? } else {reserved};
                let gas_count = if activate { count + 1 } else {count};
                let info = self.api.info(&source)?;
                let gram = i64::try_from(JETTON_GAS)? * gas_count + RESERVE;
                ensure!(integer(&info["balance"])? >= gram, "Для чеков нужен резерв {} GRAM на сетевые комиссии.", display(gram, Asset::Gram));
                let (jetton_wallet, balance) = self.api.usdt_wallet(&owner.address)?.context("На кошельке создателя нет USDT.")?;
                ensure!(balance >= required, "Недостаточно USDT с учётом активных чеков.");
                ensure!(now()? <= check.expires, "Срок действия чека истёк.");
                if activate {
                    self.db.execute("INSERT INTO checks(reference,creator,slot,amount,expires,state) VALUES(?,?,?,?,?,'active')",
                        params![reference,creator,slot,check.amount,check.expires])?;
                } else {
                    let dest = wallet::wallet(&self.master, self.bot_id, uid)?.address;
                    let (seq, deploy) = seqno(&info)?;
                    let expires = now()?.checked_add(180).context("Неверное время устройства.")?.min(check.expires);
                    let payload = wallet::jetton_transfer_payload(&owner.address, &dest, check.amount.try_into()?, slot.try_into()?)?;
                    let (boc, hash) = wallet::sign_message(&owner, &jetton_wallet, true, JETTON_GAS, payload, seq, expires, deploy)?;
                    let db = self.db.unchecked_transaction()?;
                    let changed = db.execute("UPDATE checks SET state='signed',claimant=? WHERE reference=? AND state='active'",
                        params![uid,reference])?;
                    ensure!(changed == 1, "Чек уже обработан.");
                    db.execute("INSERT INTO withdrawals(uid,id,dest,amount,state,seq,expires,boc,body_hash,asset,network)
                        VALUES(?,?,?,?,'signed',?,?,?,?, 'USDT','ton')",
                        params![creator,slot,dest.to_base64_url_flags(true,false),check.amount,seq,expires,boc,hash])?;
                    db.commit()?;
                    let _ = self.api.call("sendBoc", json!({"boc":boc}), true);
                    return Ok(View::Check {amount: display(check.amount, Asset::Usdt), status: "Ожидает подтверждения в TON",
                        actions: vec![("Обновить статус", format!("s:{reference}"))]});
                }
            }
            "s" => {}
            _ => return Err(anyhow!("Неизвестное действие.")),
        }
        self.check_screen(uid, reference)
    }

    fn open_invoice(&self, uid: i64, reference: &str) -> Result<View> {
        let invoice = inline_payments::open_invoice(&self.master, self.bot_id, reference)?;
        let mut payment = inline_payments::invoice_payment(&self.db, reference)?;
        if let Some((payer, id, state)) = &payment {
            if state == "signed" {
                if let Some(job) = latest(&self.db, *payer)?.filter(|job| job.id == *id) {
                    let source = wallet::wallet(&self.master, self.bot_id, *payer)?.address.to_base64_url_flags(true, false);
                    let _ = reconcile(&self.db, &self.api, *payer, &source, job);
                    payment = inline_payments::invoice_payment(&self.db, reference)?;
                }
            }
        }
        let status = match payment.as_ref().map(|(_,_,state)| state.as_str()) {
            Some("sent") => "Оплачен",
            Some("signed") => "Ожидает подтверждения в TON",
            _ if now()? > invoice.expires => "Срок действия истёк",
            _ => "Ожидает оплаты",
        };
        let action = if status == "Ожидает оплаты" && uid != invoice.recipient {
            Some(("Перейти к оплате", format!("p:{reference}")))
        } else if status == "Ожидает подтверждения в TON" {
            Some(("Обновить статус", format!("v:{reference}")))
        } else {
            None
        };
        Ok(View::Invoice {amount: display(invoice.amount, Asset::Usdt), status, action})
    }

    fn draft_invoice(&self, uid: i64, id: i64, reference: &str, owner: &TonAddress) -> Result<View> {
        let invoice = inline_payments::open_invoice(&self.master, self.bot_id, reference)?;
        ensure!(uid != invoice.recipient, "Свой счёт оплатить нельзя.");
        ensure!(now()? <= invoice.expires, "Срок действия счёта истёк.");
        if let Some((_, _, state)) = inline_payments::invoice_payment(&self.db, reference)? {
            if matches!(state.as_str(), "signed" | "sent") { return self.open_invoice(uid, reference); }
        }
        if let Some(job) = latest(&self.db, uid)? {
            if matches!(job.state.as_str(), "draft" | "signed") || job.id >= id {
                return Ok(job_view(&job));
            }
        }
        let dest = wallet::wallet(&self.master, self.bot_id, invoice.recipient)?.address.to_base64_url_flags(true, false);
        let db = self.db.unchecked_transaction()?;
        let view = self.draft(uid, id, Asset::Usdt, Network::Ton, invoice.amount, &dest, owner)?;
        db.execute("INSERT INTO invoice_drafts(payer,withdrawal,reference) VALUES(?,?,?)", params![uid,id,reference])?;
        db.commit()?;
        Ok(view)
    }

    fn swap_quote(&self, from: Asset, amount: i64) -> Result<ExchangeQuote> {
        use std::process::{Command, Stdio};
        let to = if from == Asset::Gram { Asset::Usdt } else { Asset::Gram };
        let request = json!({"from": from.symbol(), "to": to.symbol(), "amount": amount.to_string()});
        let mut child = Command::new("node")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/chains/swap-quote.mjs"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().context("Не удалось запустить расчёт обмена.")?;
        child.stdin.take().context("Не удалось передать сумму.")?.write_all(&serde_json::to_vec(&request)?)?;
        let output = child.wait_with_output()?;
        let response: Value = serde_json::from_slice(&output.stdout).context("Некорректный ответ Omniston.")?;
        ensure!(output.status.success(), "{}", response["error"].as_str().unwrap_or("Котировка недоступна."));
        let result = &response["result"];
        let receive = integer(&result["output"])?;
        let minimum = integer(&result["minimum"])?;
        let fee = integer(&result["integratorFee"])?;
        ensure!(minimum > 0 && minimum <= receive && fee >= 0, "Котировка содержит некорректные суммы.");
        Ok(ExchangeQuote {
            from: from.symbol(),
            to: to.symbol(),
            input: display(amount, from),
            output: display(receive, to),
            minimum: display(minimum, to),
            fee: display(fee, to),
            network_budget: integer(&result["networkBudget"]).ok()
                .map(|units| format!("до {} GRAM", display(units, Asset::Gram))),
        })
    }

    fn withdrawal_input(&self, uid: i64, id: i64, input: &str, owner: &TonAddress) -> Result<Option<View>> {
        let mut steps = self.withdrawal_steps.borrow_mut();
        match input {
            "/swap" => {
                steps.remove(&uid);
                return Ok(Some(View::SwapDirection));
            }
            "swap:gram" | "swap:usdt" => {
                let from = if input == "swap:gram" { Asset::Gram } else { Asset::Usdt };
                steps.insert(uid, WithdrawalStep::SwapAmount(from));
                return Ok(Some(swap_amount_view(from)));
            }
            "Главное меню" => {
                steps.remove(&uid);
                return Ok(Some(View::MainMenu));
            }
            "Назад" => {
                let reply = match steps.remove(&uid) {
                    Some(WithdrawalStep::Address(asset, network, _)) => {
                        steps.insert(uid, WithdrawalStep::Amount(asset, network));
                        View::Amount { asset: asset.symbol(), network }
                    }
                    Some(WithdrawalStep::Amount(Asset::Usdt, _)) => {
                        steps.insert(uid, WithdrawalStep::Network);
                        View::Networks { withdrawal: true }
                    }
                    Some(WithdrawalStep::Amount(_, _)) | Some(WithdrawalStep::Network) => {
                        steps.insert(uid, WithdrawalStep::Asset);
                        View::Asset
                    }
                    _ => View::MainMenu,
                };
                return Ok(Some(reply));
            }
            "Вывести" | "/withdraw" => {
                if let Some(job) = latest(&self.db, uid)? {
                    if job.state == "draft" || job.state == "signed" {
                        steps.remove(&uid);
                        return Ok(Some(job_view(&job)));
                    }
                }
                steps.insert(uid, WithdrawalStep::Asset);
                return Ok(Some(View::Asset));
            }
            "Пополнить" | "Баланс" | "Статус" => {
                steps.remove(&uid);
                return Ok(None);
            }
            _ if input.starts_with('/') => {
                steps.remove(&uid);
                return Ok(None);
            }
            _ => {}
        }
        match steps.get(&uid) {
            Some(WithdrawalStep::Asset) => {
                let Some(asset) = Asset::parse(input) else { return Ok(Some(View::Asset)); };
                let Some(network) = asset.network() else {
                    steps.insert(uid, WithdrawalStep::Network);
                    return Ok(Some(View::Networks { withdrawal: true }));
                };
                steps.insert(uid, WithdrawalStep::Amount(asset, network));
                Ok(Some(View::Amount { asset: asset.symbol(), network }))
            }
            Some(WithdrawalStep::Network) => {
                let network = input.strip_prefix("withdraw:").and_then(Network::parse);
                let Some(network) = network.filter(|network| Asset::Usdt.supports(*network)) else { return Ok(Some(View::Networks { withdrawal: true })) };
                steps.insert(uid, WithdrawalStep::Amount(Asset::Usdt, network));
                Ok(Some(View::Amount { asset: "USDT", network }))
            }
            Some(&WithdrawalStep::Amount(asset, network)) => {
                let amount = amount_units(&input.replace(',', "."), asset)
                    .with_context(|| format!("Введи сумму числами, например 1,25. Для {} доступно до {} знаков после запятой.",
                        asset.symbol(), asset.decimals()))?;
                ensure!(amount > 0 && amount.checked_add(RESERVE).is_some(), "Введи положительную сумму.");
                steps.insert(uid, WithdrawalStep::Address(asset, network, amount));
                Ok(Some(View::Recipient { amount: format!("{} {}", display(amount, asset), asset.symbol()), network }))
            }
            Some(&WithdrawalStep::Address(asset, network, amount)) => {
                let reply = self.draft(uid, id, asset, network, amount, input, owner)?;
                steps.remove(&uid);
                Ok(Some(reply))
            }
            Some(&WithdrawalStep::SwapAmount(asset)) => {
                let amount = amount_units(&input.replace(',', "."), asset)?;
                ensure!(amount > 0, "Введи положительную сумму.");
                drop(steps);
                let result = self.swap_quote(asset, amount)?;
                self.withdrawal_steps.borrow_mut().remove(&uid);
                Ok(Some(View::SwapQuote(result.text())))
            }
            None => Ok(None),
        }
    }
    fn handle(&self,uid:i64,id:i64,input:&str)->Result<View> {
        let wallet=wallet::wallet(&self.master,self.bot_id,uid)?;
        let source=wallet.address.to_base64_url_flags(true,false);
        let input = input.trim();
        if let Some((action, reference)) = input.split_once(':') {
            if matches!(action, "a" | "r" | "x" | "s") && reference.starts_with("c_") {
                self.withdrawal_steps.borrow_mut().remove(&uid);
                return self.check_action(uid, id, action, reference);
            }
        }
        if let Some(reference) = input.strip_prefix("v:").filter(|reference| reference.starts_with("i_")) {
            return self.open_invoice(uid, reference);
        }
        if let Some(reference) = input.strip_prefix("p:i_") {
            self.withdrawal_steps.borrow_mut().remove(&uid);
            return self.draft_invoice(uid, id, &format!("i_{reference}"), &wallet.address);
        }
        if input == "receive:usdt" {
            self.withdrawal_steps.borrow_mut().remove(&uid);
            return Ok(View::Networks { withdrawal: false });
        }
        let usdt_network = input.strip_prefix("receive-usdt:").and_then(Network::parse)
            .filter(|network| Asset::Usdt.supports(*network));
        let native_network = input.strip_prefix("receive:").and_then(Network::parse);
        if let Some(network) = usdt_network.or(native_network) {
            self.withdrawal_steps.borrow_mut().remove(&uid);
            let native = Asset::parse(network.fee_coin()).context("Неизвестная валюта сети.")?;
            let asset = if usdt_network.is_some() { Asset::Usdt } else { native };
            if network == Network::Ton {
                return Ok(View::Receive {network, asset: asset.symbol(), address: source, balance: None});
            }
            let overview = self.chain(uid, network, native, json!({"action":"overview"}))?;
            let address = overview["address"].as_str().context("Сеть не вернула адрес.")?.to_owned();
            let amount = integer(&overview["balances"][asset.symbol()])
                .map(|amount| format!("{} {}", display(amount, asset), asset.symbol()))
                .unwrap_or_else(|_| "временно недоступен".into());
            return Ok(View::Receive {network, asset: asset.symbol(), address, balance: Some(amount)});
        }
        if let Some(reply) = self.withdrawal_input(uid, id, input, &wallet.address)? {
            return Ok(reply);
        }
        let mut args=input.split_whitespace();
        let cmd=match args.next().unwrap_or("") {
            "Пополнить"=>"/deposit", "Баланс"=>"/balance", "Вывести"=>"/withdraw", "Статус"=>"/status", other=>other,
        };
        match cmd {
            "/help"=>return Ok(View::Help),
            "/deposit"=>return Ok(View::DepositAssets),
            "/start"=>{
                if let Some(parameter) = args.next() {
                    if let Some(reference) = parameter.strip_prefix("w_") {
                        return mini_app::open_intent(self, uid, id, reference);
                    }
                    if parameter == "status" {
                        return self.handle(uid, id, "/status");
                    }
                    if parameter.starts_with("i_") { return self.open_invoice(uid, parameter); }
                    if parameter.starts_with("c_") { return self.check_screen(uid, parameter); }
                    if parameter.starts_with("pay_") {
                        let (kind, amount) = inline_payments::open(&self.master, self.bot_id, parameter, now()?)?;
                        return Ok(View::PaymentDraft {kind: kind.title(), amount: display(amount, Asset::Usdt)});
                    }
                }
                return Ok(View::MainMenu);
            },
            "/wallet"|"/balance"=>return Ok(wallet_view(None, "Загружаю баланс…")),
            "/withdraw"=>{
                if let Some(j)=latest(&self.db,uid)? {
                    if j.state=="draft"||j.state=="signed"||j.id>=id {return Ok(job_view(&j))}
                }
                let Some(s)=args.next() else {return Ok(View::Asset)};
                let (asset, amount) = if s.eq_ignore_ascii_case("USDT") {
                    (Asset::Usdt, args.next().context("Укажи сумму USDT.")?)
                } else {
                    (Asset::Gram, s)
                };
                let n = amount_units(&amount.replace(',', "."), asset)?;
                let dest=args.next().context("Укажи адрес получателя после суммы.")?;
                ensure!(args.next().is_none(), "После суммы укажи один адрес получателя.");
                return self.draft(uid, id, asset, Network::Ton, n, dest, &wallet.address);
            }
            "/history"=>return self.history(uid),
            "/status"=>{},
            _ if cmd.starts_with("/confirm_")||cmd.starts_with("/cancel_")=>{
                let (action,number)=cmd.split_once('_').context("Неверная команда.")?;
                let j=latest(&self.db,uid)?.context("Заявок пока нет.")?;
                ensure!(Some(j.id)==number.parse().ok(),"Эта заявка больше не активна.");
                if j.state=="draft" {
                    if action=="/cancel" {
                        self.db.execute("UPDATE withdrawals SET state='cancelled' WHERE uid=? AND id=?",params![uid,j.id])?;
                    } else {
                        if j.network != Network::Ton { return self.prepare_external(uid, &j); }
                        let invoice: Option<String> = self.db.query_row(
                            "SELECT reference FROM invoice_drafts WHERE payer=? AND withdrawal=?",
                            params![uid,j.id], |row| row.get(0)).optional()?;
                        if let Some(reference) = &invoice {
                            let details = inline_payments::open_invoice(&self.master, self.bot_id, reference)?;
                            ensure!(now()? <= details.expires, "Срок действия счёта истёк.");
                        }
                        let info=self.api.info(&source)?;
                        let (check_usdt, check_count) = self.check_reserve(uid)?;
                        let gram_required = match j.asset {
                            Asset::Gram => j.amount + RESERVE,
                            Asset::Usdt => i64::try_from(JETTON_GAS)? + RESERVE,
                            _ => return Err(anyhow!("Эта валюта не используется в TON.")),
                        };
                        let gram_required = gram_required.checked_add(i64::try_from(JETTON_GAS)? * check_count)
                            .context("Сумма слишком велика.")?;
                        ensure!(integer(&info["balance"])? >= gram_required,
                            "Для этого вывода нужно {} GRAM с учётом сетевой комиссии.", display(gram_required, Asset::Gram));
                        let (seq,deploy)=seqno(&info)?;
                        let expires=now()?.checked_add(180).context("Неверное время устройства.")?;
                        let (boc,hash) = match j.asset {
                            Asset::Gram => wallet::sign(&wallet,&j.dest,j.amount,seq,expires,deploy)?,
                            Asset::Usdt => {
                                let (jetton_wallet, balance) = self.api.usdt_wallet(&wallet.address)?.context("На кошельке нет USDT.")?;
                                ensure!(balance >= j.amount.checked_add(check_usdt).context("Сумма слишком велика.")?,
                                    "Недостаточно USDT с учётом активных чеков.");
                                let (destination, _) = wallet::recipient(&j.dest)?;
                                let payload = wallet::jetton_transfer_payload(&wallet.address, &destination, j.amount.try_into()?, j.id.try_into()?)?;
                                wallet::sign_message(&wallet, &jetton_wallet, true, JETTON_GAS, payload, seq, expires, deploy)?
                            }
                            _ => return Err(anyhow!("Эта валюта не используется в TON.")),
                        };
                        let db = self.db.unchecked_transaction()?;
                        if let Some(reference) = &invoice {
                            inline_payments::lock_invoice(&db, reference, uid, j.id)?;
                        }
                        let changed = db.execute("UPDATE withdrawals SET state='signed',seq=?,expires=?,boc=?,body_hash=? WHERE uid=? AND id=? AND state='draft'",
                            params![seq,expires,boc,hash,uid,j.id])?;
                        ensure!(changed == 1, "Заявка уже обработана.");
                        db.commit()?;
                        let _=self.api.call("sendBoc",json!({"boc":boc}),true);
                        return Ok(View::Transfer("Перевод подписан. Статус можно проверить через несколько секунд.".into()))
                    }
                }
            }
            _=>return Ok(View::Help)
        }
        match latest(&self.db,uid)? {
            Some(j) if j.state == "draft" => Ok(job_view(&j)),
            Some(j) if j.network != Network::Ton => self.external_status(uid, &j),
            Some(j)=>reconcile(&self.db,&self.api,uid,&source,j).map(View::Transfer),
            None=>Ok(View::Transfer("Заявок пока нет.".into()))
        }
    }
}

#[derive(Default)]
struct BalanceScreen {
    active_message: Option<i64>,
    cached: Option<(Instant, String)>,
    verified_usdt: Option<(Instant, TonAddress)>,
    queued: bool,
}

struct BalanceRequest {
    uid: i64,
    owner: TonAddress,
}

fn balance_worker(api: Api, screens: Arc<Mutex<HashMap<i64, BalanceScreen>>>, requests: mpsc::Receiver<BalanceRequest>) {
    while let Ok(job) = requests.recv() {
        let mut verified = {
            let mut screens = screens.lock().unwrap();
            let Some(screen) = screens.get_mut(&job.uid) else { continue };
            if screen.active_message.is_none() {
                screen.queued = false;
                continue;
            }
            screen.verified_usdt.clone()
        };
        let started = Instant::now();
        let (text, complete) = api.balances(&job.owner, &mut verified);
        eprintln!("Обновление баланса: {} мс, оба ответа: {complete}", started.elapsed().as_millis());
        let mut screens = screens.lock().unwrap();
        let screen = screens.entry(job.uid).or_default();
        screen.queued = false;
        screen.verified_usdt = verified;
        if complete { screen.cached = Some((Instant::now(), text.clone())); }
        let Some(message_id) = screen.active_message.take() else { continue };
        let (text, markup) = ui::render(wallet_view(Some(text), "").into());
        if let Err(error) = api.call("editMessageText", json!({
            "chat_id": job.uid, "message_id": message_id, "text": text, "parse_mode": "HTML",
            "reply_markup": markup
        }), false) {
            eprintln!("{error}");
        }
    }
}

fn main()->Result<()> {
    fs::create_dir_all("data-mainnet")?;
    env::set_current_dir("data-mainnet")?;
    let lock=OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open("run.lock")?;
    lock.try_lock_exclusive().context("Уже запущен другой экземпляр.")?;
    let api=Api{client:Client::builder().timeout(Duration::from_secs(35)).build()?,token:env::var("BOT_TOKEN")?,rpc_key:env::var("TONCENTER_KEY").unwrap_or_default(),next_rpc:Arc::new(Mutex::new(None))};
    let profile = api.call("getMe", json!({}), false)?;
    let telegram_bot_id = integer(&profile["id"])?;
    let bot_id = match env::var("ASTRAL_WALLET_BOT_ID") {
        Ok(value) => value.parse::<i64>().context("Некорректный ID для восстановления кошельков.")?,
        Err(env::VarError::NotPresent) => telegram_bot_id,
        Err(error) => return Err(error.into()),
    };
    let username = profile["username"].as_str().context("Telegram не вернул имя бота.")?;
    let master=master()?;
    let fingerprint=wallet::wallet(&master,bot_id,0)?.address.to_hex();
    let db=Connection::open("wallets.sqlite")?;
    db.execute_batch(include_str!("schema.sql"))?;
    let has_pin_length: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('wallet_registration') WHERE name='pin_length')",
        [], |row| row.get(0),
    )?;
    if !has_pin_length {
        db.execute_batch("ALTER TABLE wallet_registration ADD COLUMN pin_length INTEGER NOT NULL DEFAULT 6 CHECK(pin_length IN (4,6));")?;
    }
    let has_asset: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('withdrawals') WHERE name='asset')", [], |row| row.get(0))?;
    if !has_asset {
        db.execute_batch("ALTER TABLE withdrawals ADD COLUMN asset TEXT NOT NULL DEFAULT 'GRAM' CHECK(asset IN ('GRAM','USDT'));")?;
    }
    let has_network: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('withdrawals') WHERE name='network')", [], |row| row.get(0))?;
    if !has_network {
        db.execute_batch("ALTER TABLE withdrawals ADD COLUMN network TEXT NOT NULL DEFAULT 'ton' CHECK(network IN ('ton','tron','ethereum','solana'));")?;
    }
    let withdrawals_sql: String = db.query_row(
        "SELECT sql FROM sqlite_schema WHERE type='table' AND name='withdrawals'", [], |row| row.get(0))?;
    if !withdrawals_sql.contains("'plasma'") {
        db.execute_batch(include_str!("withdrawal_assets.sql"))?;
    }
    if bot_id == telegram_bot_id {
        db.execute("INSERT INTO identity SELECT ?,? WHERE NOT EXISTS(SELECT 1 FROM identity)",params![bot_id,fingerprint])?;
    }
    let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM identity WHERE bot=? AND fingerprint=?)",params![bot_id,fingerprint],|r|r.get(0))?;
    ensure!(valid,"Токен или мастер-ключ не соответствует базе.");
    let bot=Bot{api,db,master,bot_id,withdrawal_steps:RefCell::new(HashMap::new()),panels:RefCell::new(HashMap::new())};
    if let Ok(address) = env::var("ASTRAL_MINI_APP_LISTEN") {
        if let Err(error) = mini_app::start(&address, bot.api.clone(), bot.master.clone(), bot_id, username.to_owned()) {
            eprintln!("Mini App: {error}");
        }
    }
    println!("GRAM и USDT · TON Mainnet. Бот запущен.");
    let balance_screens = Arc::new(Mutex::new(HashMap::<i64, BalanceScreen>::new()));
    let (balance_sender, balance_requests) = mpsc::sync_channel(32);
    {
        let api = bot.api.clone();
        let screens = balance_screens.clone();
        thread::spawn(move || balance_worker(api, screens, balance_requests));
    }
    let media_chat = env::var("ASTRAL_CHECK_MEDIA_CHAT_ID").ok().and_then(|value| value.parse::<i64>().ok());
    let mut check_banners = HashMap::<i64, String>::new();
    let mut last_banner_upload: Option<Instant> = None;
    let mut offset=0;
    loop {
        let updates=match bot.api.call("getUpdates",json!({"offset":offset,"timeout":20,"allowed_updates":["message","callback_query","inline_query"]}),false){
            Ok(v)=>v,Err(e)=>{eprintln!("{e}");thread::sleep(Duration::from_secs(3));continue}
        };
        for u in updates.as_array().context("Некорректный ответ Telegram.")? {
            offset=integer(&u["update_id"])?+1;
            if let Some(inline_id) = u["inline_query"]["id"].as_str() {
                let query = &u["inline_query"];
                if let (Some(creator), Some(text)) = (query["from"]["id"].as_i64(), query["query"].as_str()) {
                    if !mini_app::registered(&bot.db, creator)? {
                        let _ = bot.api.call("answerInlineQuery", json!({
                            "inline_query_id":inline_id, "results":[], "cache_time":0,
                            "is_personal":true, "button":{"text":"Зарегистрироваться","start_parameter":"register"}
                        }), false);
                        continue;
                    }
                    let amount = inline_payments::parse_amount(text);
                    if let (Some(chat), Some(amount)) = (media_chat, amount) {
                        let ready = last_banner_upload.map_or(true, |time| time.elapsed() >= Duration::from_secs(2));
                        if ready && !check_banners.contains_key(&amount) {
                            last_banner_upload = Some(Instant::now());
                            match bot.api.upload_check_banner(chat, amount) {
                                Ok(file_id) => {
                                    if check_banners.len() >= 256 { check_banners.clear(); }
                                    check_banners.insert(amount, file_id);
                                }
                                Err(error) => eprintln!("{error}"),
                            }
                        }
                    }
                    let banner = amount.and_then(|amount| check_banners.get(&amount)).map(String::as_str);
                    let results = inline_payments::results(&bot.master, bot.bot_id, username, creator, text, inline_id, now()?, banner);
                    if let Err(error) = bot.api.call("answerInlineQuery", json!({
                        "inline_query_id": inline_id, "results": results, "cache_time": 0, "is_personal": true
                    }), false) { eprintln!("{error}"); }
                }
                continue;
            }
            let callback = &u["callback_query"];
            let (message, sender, input) = if callback.is_object() {
                (&callback["message"], &callback["from"], callback["data"].as_str())
            } else {
                let message = &u["message"];
                (message, &message["from"], message["text"].as_str())
            };
            let (Some(uid), Some(id), Some(input)) = (sender["id"].as_i64(), message["message_id"].as_i64(), input) else {continue};
            if message["chat"]["type"] != "private" || message["chat"]["id"].as_i64() != Some(uid) {continue}
            if !mini_app::registered(&bot.db, uid)? {
                if let Some(callback_id) = callback["id"].as_str() {
                    let _ = bot.api.call("answerCallbackQuery", json!({"callback_query_id": callback_id}), false);
                }
                let url = env::var("ASTRAL_MINI_APP_URL").ok().filter(|url| url.starts_with("https://"));
                let markup = url.map(|url| json!({"inline_keyboard":[[
                    {"text":"Зарегистрироваться","web_app":{"url":url}}
                ]]}));
                let _ = bot.api.call("sendMessage", json!({
                    "chat_id":uid, "text":"Открой AstralWallet и задай PIN из четырёх цифр. После регистрации вернись сюда и отправь /start.",
                    "reply_markup":markup
                }), false);
                continue;
            }
            if callback.is_object() {
                if let Some(callback_id) = callback["id"].as_str() {
                    let _ = bot.api.call("answerCallbackQuery", json!({"callback_query_id": callback_id}), false);
                }
                if let Some(panel) = bot.panels.borrow().get(&uid) {
                    if panel.id != id {continue}
                }
                if !matches!(input, "/start" | "/wallet" | "/deposit" | "/withdraw" | "/swap" | "swap:gram" | "swap:usdt" | "/history" | "/status" | "/balance" | "receive:usdt" | "GRAM" | "USDT" | "Назад")
                    && Asset::parse(input).is_none() && !input.starts_with("p:i_") && !input.starts_with("v:i_")
                    && !input.split_once(':').is_some_and(|(action, reference)| matches!(action, "a" | "r" | "x" | "s") && reference.starts_with("c_")) && !input.starts_with("/confirm_") && !input.starts_with("/cancel_")
                    && !input.split_once(':').is_some_and(|(action, network)| {
                        Network::parse(network).is_some_and(|network| match action {
                            "receive" => true,
                            "receive-usdt" | "withdraw" => Asset::Usdt.supports(network),
                            _ => false,
                        })
                    }) {continue}
            }
            let command = input.split_whitespace().next();
            let wallet_opened = matches!(command, Some("/wallet" | "/balance" | "Баланс"));
            let (cached, recent) = {
                let mut screens = balance_screens.lock().unwrap();
                let screen = screens.entry(uid).or_default();
                screen.active_message = None;
                match &screen.cached {
                    Some((time, text)) => {
                        let max_age = if command == Some("/wallet") { 12 } else { 3 };
                        (Some(text.clone()), time.elapsed() < Duration::from_secs(max_age))
                    }
                    None => (None, false),
                }
            };
            let refresh_balance = wallet_opened && !recent;
            let reply = match bot.handle(uid, id, input) {
                Ok(View::Wallet { .. }) if wallet_opened => {
                    wallet_view(cached, if refresh_balance { "Обновляю баланс…" } else { "" }).into()
                },
                Ok(view) => view.into(),
                Err(error) => {
                    let draft = latest(&bot.db, uid).ok().flatten().filter(|job| {
                        job.state == "draft" && input.strip_prefix("/confirm_").and_then(|id| id.parse().ok()) == Some(job.id)
                    });
                    let view = if let Some(job) = draft {
                        job_view(&job)
                    } else {
                        match bot.withdrawal_steps.borrow().get(&uid) {
                            Some(WithdrawalStep::Asset) => View::Asset,
                            Some(WithdrawalStep::Network) => View::Networks { withdrawal: true },
                            Some(WithdrawalStep::SwapAmount(asset)) => swap_amount_view(*asset),
                            Some(WithdrawalStep::Amount(asset, network)) => View::Amount { asset: asset.symbol(), network: *network },
                            Some(WithdrawalStep::Address(asset, network, amount)) => View::Recipient {
                                amount: format!("{} {}", display(*amount, *asset), asset.symbol()), network: *network,
                            },
                            None if input.starts_with("receive-usdt:") => View::Networks { withdrawal: false },
                            None if input.starts_with("receive:") => View::DepositAssets,
                            None => View::Transfer("Проверь детали операции и попробуй ещё раз.".into()),
                        }
                    };
                    Screen { view, error: Some(error.to_string()) }
                }
            };
            if let Err(error) = bot.send_reply(uid, reply, input, callback.is_object().then_some(Panel { id, banner: message["photo"].is_array() })) {
                eprintln!("{error}");
                continue;
            }
            if refresh_balance {
                if let Some(&Panel { id: message_id, banner: false }) = bot.panels.borrow().get(&uid) {
                    let owner = wallet::wallet(&bot.master, bot.bot_id, uid)?.address;
                    let send = {
                        let mut screens = balance_screens.lock().unwrap();
                        let screen = screens.entry(uid).or_default();
                        screen.active_message = Some(message_id);
                        let send = !screen.queued;
                        screen.queued = true;
                        send
                    };
                    if send && balance_sender.try_send(BalanceRequest {uid, owner}).is_err() {
                        if let Some(screen) = balance_screens.lock().unwrap().get_mut(&uid) {
                            screen.queued = false;
                            screen.active_message = None;
                        }
                        let text = wallet_view(None, "Много запросов. Обнови баланс чуть позже.").into();
                        if let Err(error) = bot.send_reply(uid, text, "/balance", None) {eprintln!("{error}")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod usdt_tests {
    use super::*;

    #[test]
    fn wallet_flow_creates_a_draft_and_records_cancellation() -> Result<()> {
        let bot = Bot {
            api: Api { client: Client::new(), token: String::new(), rpc_key: String::new(), next_rpc: Arc::new(Mutex::new(None)) },
            db: Connection::open_in_memory()?,
            master: vec![42; 32],
            bot_id: 1,
            withdrawal_steps: RefCell::new(HashMap::new()),
            panels: RefCell::new(HashMap::new()),
        };
        bot.db.execute_batch(include_str!("schema.sql"))?;
        bot.db.execute_batch("ALTER TABLE withdrawals ADD COLUMN asset TEXT NOT NULL DEFAULT 'GRAM'; ALTER TABLE withdrawals ADD COLUMN network TEXT NOT NULL DEFAULT 'ton'")?;
        let destination = wallet::wallet(&bot.master, bot.bot_id, 11)?.address.to_base64_url_flags(true, false);
        let screen = |id, input: &str| -> Result<(String, Value)> {
            Ok(ui::render(bot.handle(10, id, input)?.into()))
        };
        let (_, menu) = screen(1, "/start")?;
        assert_eq!(menu["inline_keyboard"][0][0]["text"], "Кошелёк");
        assert!(menu["inline_keyboard"][0][0]["callback_data"] == "/wallet"
            || menu["inline_keyboard"][0][0]["web_app"]["url"].is_string());
        assert_eq!(menu["inline_keyboard"][0][1]["text"], "Обмен");
        let (_, wallet) = screen(1, "/wallet")?;
        assert_eq!(wallet["inline_keyboard"][0][0]["callback_data"], "/deposit");
        assert_eq!(wallet["inline_keyboard"][0][1]["callback_data"], "/withdraw");
        assert_eq!(wallet["inline_keyboard"][2][0]["callback_data"], "/start");
        assert_eq!(screen(1, "/withdraw")?.1["inline_keyboard"][1][2]["callback_data"], "USDT");
        assert!(screen(2, "BTC")?.0.contains("Bitcoin"));
        assert!(screen(3, "Назад")?.0.contains("Валюта"));
        assert!(screen(2, "USDT")?.0.contains("Выбери сеть"));
        assert!(screen(2, "withdraw:ton")?.0.contains("2 из 3"));
        assert!(screen(3, "1,25")?.0.contains("1.25 USDT"));
        assert!(screen(4, "Назад")?.0.contains("2 из 3"));
        assert!(screen(5, "2")?.0.contains("2 USDT"));
        let (text, buttons) = screen(6, &destination)?;
        assert!(text.contains(&destination));
        assert_eq!(buttons["inline_keyboard"][0][0]["callback_data"], "/confirm_6");
        assert!(screen(7, "/history")?.0.contains("2 USDT · ждёт подтверждения"));
        assert!(screen(8, "/cancel_5").is_err());
        assert!(screen(9, "/cancel_6")?.0.contains("отменена"));
        assert!(screen(10, "/history")?.0.contains("2 USDT · отменён"));
        assert_eq!(screen(11, "/swap")?.1["inline_keyboard"][0][0]["callback_data"], "swap:gram");
        assert!(screen(12, "swap:usdt")?.0.contains("Введи сумму в USDT"));
        let (_, currencies) = screen(11, "/deposit")?;
        assert_eq!(currencies["inline_keyboard"][1][2], json!({"text":"USDT","callback_data":"receive:usdt","icon_custom_emoji_id":"5406841020769936275"}));
        assert_eq!(currencies["inline_keyboard"][0][1]["text"], "ETH");
        let (_, networks) = screen(12, "receive:usdt")?;
        assert_eq!(networks["inline_keyboard"][0][0]["callback_data"], "receive-usdt:ton");
        assert_eq!(networks["inline_keyboard"][2][0]["callback_data"], "receive-usdt:solana");
        assert!(screen(13, "receive-usdt:ton")?.0.contains("Валюта: <b>USDT</b>"));
        let (text, buttons) = screen(14, "receive:ton")?;
        assert!(text.contains("Валюта: <b>GRAM</b>"));
        assert!(text.contains("<code>"));
        assert!(buttons["inline_keyboard"][0][0]["copy_text"]["text"].is_string());
        Ok(())
    }

    #[test]
    fn inline_invoice_locks_once_and_unclaimed_check_can_be_cancelled() -> Result<()> {
        let bot = Bot {
            api: Api { client: Client::new(), token: String::new(), rpc_key: String::new(), next_rpc: Arc::new(Mutex::new(None)) },
            db: Connection::open_in_memory()?,
            master: vec![42; 32],
            bot_id: 1,
            withdrawal_steps: RefCell::new(HashMap::new()),
            panels: RefCell::new(HashMap::new()),
        };
        bot.db.execute_batch(include_str!("schema.sql"))?;
        bot.db.execute_batch("ALTER TABLE withdrawals ADD COLUMN asset TEXT NOT NULL DEFAULT 'GRAM'; ALTER TABLE withdrawals ADD COLUMN network TEXT NOT NULL DEFAULT 'ton'")?;
        let links = inline_payments::results(&bot.master, bot.bot_id, "AstralWalletBot", 100, "5", "query", now()?, None);
        let invoice = links[1]["id"].as_str().unwrap();
        let check = links[0]["id"].as_str().unwrap();
        assert!(matches!(bot.handle(100, 1, &format!("/start {invoice}"))?, View::Invoice { action: None, .. }));
        assert!(matches!(bot.handle(200, 1, &format!("/start {invoice}"))?, View::Invoice { action: Some(_), .. }));
        for payer in [200, 300] {
            let draft = bot.handle(payer, 2, &format!("p:{invoice}"))?;
            assert!(matches!(draft, View::Review { .. }));
            let job = latest(&bot.db, payer)?.unwrap();
            assert_eq!(job.amount, 5_000_000);
            assert_eq!(job.dest, wallet::wallet(&bot.master, bot.bot_id, 100)?.address.to_base64_url_flags(true, false));
        }
        inline_payments::lock_invoice(&bot.db, invoice, 200, 2)?;
        bot.db.execute("UPDATE withdrawals SET state='signed' WHERE uid=200 AND id=2", [])?;
        assert!(inline_payments::lock_invoice(&bot.db, invoice, 300, 2).is_err());
        bot.db.execute("UPDATE withdrawals SET state='sent' WHERE uid=200 AND id=2", [])?;
        assert!(inline_payments::lock_invoice(&bot.db, invoice, 300, 2).is_err());
        assert!(matches!(bot.handle(300, 3, &format!("v:{invoice}"))?, View::Invoice {status:"Оплачен", action:None, ..}));

        let expires = inline_payments::open_check(&bot.master, bot.bot_id, check)?.expires;
        bot.db.execute("INSERT INTO checks(reference,creator,slot,amount,expires,state) VALUES(?,100,4,5000000,?,'active')", params![check,expires])?;
        assert_eq!(bot.check_reserve(100)?, (5_000_000, 1));
        assert!(bot.handle(200, 5, &format!("x:{check}")).is_err());
        assert!(matches!(bot.handle(100, 5, &format!("x:{check}"))?, View::Check {status:"Отменён", ..}));
        assert_eq!(bot.check_reserve(100)?, (0, 0));
        assert!(matches!(bot.handle(200, 6, &format!("r:{check}"))?, View::Check {status:"Отменён", ..}));
        Ok(())
    }

    #[test]
    fn exact_amount_and_finalized_matching_transfer() -> Result<()> {
        assert_eq!(amount_units("1.000001", Asset::Usdt)?, 1_000_001);
        assert!(amount_units("1.0000001", Asset::Usdt).is_err());
        assert_eq!(display(1_000_001, Asset::Usdt), "1.000001");

        let source = wallet::wallet(&[42;32], 1, 10)?.address;
        let destination = wallet::wallet(&[42;32], 1, 11)?.address;
        let job = Job { network: Network::Ton, asset: Asset::Usdt, id: 12, dest: destination.to_hex(), amount: 1_000_001,
            state: "signed".into(), seq: 0, expires: 0, boc: String::new(), hash: String::new() };
        let mut actions = json!({"actions": [{
            "transactions": ["wallet-tx"], "type": "jetton_transfer", "finality": "finalized", "success": true,
            "details": {"asset": USDT_MASTER, "sender": source.to_hex(), "receiver": destination.to_hex(),
                "query_id": "12", "amount": "1000001"}
        }]});
        assert_eq!(usdt_outcome(&actions, "wallet-tx", &source, &destination, &job)?, Some(true));
        actions["actions"][0]["success"] = json!(false);
        assert_eq!(usdt_outcome(&actions, "wallet-tx", &source, &destination, &job)?, Some(false));
        actions["actions"][0]["finality"] = json!("pending");
        assert_eq!(usdt_outcome(&actions, "wallet-tx", &source, &destination, &job)?, None);
        actions["actions"][0]["finality"] = json!("finalized");
        actions["actions"][0]["details"]["asset"] = json!(source.to_hex());
        assert_eq!(usdt_outcome(&actions, "wallet-tx", &source, &destination, &job)?, None);

        let payload = wallet::jetton_transfer_payload(&source, &destination, 1_000_001, 12)?;
        let mut parser = payload.parser();
        assert_eq!(parser.load_u32(32)?, 0x0f8a7ea5);
        assert_eq!(parser.load_u64(64)?, 12);
        assert_eq!(parser.load_coins()?, 1_000_001u64.into());
        assert_eq!(parser.load_address()?, destination);
        assert_eq!(parser.load_address()?, source);
        assert!(!parser.load_bit()?);
        assert_eq!(parser.load_coins()?, 1u64.into());
        assert!(!parser.load_bit()?);
        Ok(())
    }
}
