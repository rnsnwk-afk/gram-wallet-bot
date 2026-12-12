use std::{collections::BTreeMap, fs::File, io::Read, path::PathBuf, time::Duration};

use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::Sha256;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::{amount_units, display, inline_payments, integer, latest, now, wallet, Api, Asset, Bot, Network, View, RESERVE};

const SESSION_AGE: u32 = 30 * 60;
const INTENT_AGE: u32 = 10 * 60;
const MAX_REQUEST: u64 = 12 * 1024;
const STATIC: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/mini-app/dist");

pub fn start(address: &str, api: Api, master: Vec<u8>, bot_id: i64, username: String) -> Result<()> {
    let socket: std::net::SocketAddr = address.parse().context("Некорректный адрес Mini App.")?;
    ensure!(socket.ip().is_loopback(), "HTTP Mini App можно слушать только локально. Для Telegram подключи HTTPS-прокси.");
    let server = Server::http(socket).map_err(|_| anyhow::anyhow!("Не удалось запустить HTTP Mini App."))?;
    let db_path = std::env::current_dir()?.join("wallets.sqlite");
    std::thread::spawn(move || {
        let result = run(&server, api, master, bot_id, &username, db_path);
        if let Err(error) = result { eprintln!("Mini App: {error}"); }
    });
    println!("Mini App слушает {socket}");
    Ok(())
}

fn run(server: &Server, api: Api, master: Vec<u8>, bot_id: i64, username: &str, db_path: PathBuf) -> Result<()> {
    ensure!(
        !username.is_empty() && username.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
        "Некорректное имя бота."
    );
    // Chain lookups may wait on four public networks. Keep PIN and wallet requests responsive.
    let (tx,rx) = std::sync::mpsc::sync_channel::<Request>(2);
    let portfolio_bot = Bot {api:api.clone(),db:Connection::open(&db_path)?,master:master.clone(),bot_id,
        withdrawal_steps:Default::default(),panels:Default::default()};
    let portfolio_username = username.to_owned();
    std::thread::spawn(move || {
        for mut request in rx {
            let result = handle_api(&portfolio_bot,&portfolio_username,None,&mut request,"/api/portfolio");
            respond(request,"/api/portfolio",result);
        }
    });
    let db = Connection::open(db_path)?;
    db.busy_timeout(Duration::from_secs(3))?;
    let bot = Bot {api, db, master, bot_id, withdrawal_steps: Default::default(), panels: Default::default()};
    let media_chat = std::env::var("ASTRAL_CHECK_MEDIA_CHAT_ID").ok().and_then(|value| value.parse::<i64>().ok());
    for mut request in server.incoming_requests() {
        let path = request.url().split('?').next().unwrap_or("").to_owned();
        if path=="/api/portfolio" {
            if let Err(err)=tx.try_send(request) {
                let req=match err {
                    std::sync::mpsc::TrySendError::Full(r)|std::sync::mpsc::TrySendError::Disconnected(r)=>r
                };
                respond(req,&path,json_response(503,json!({"error":"Сети заняты. Повтори обновление."})));
            }
            continue;
        }
        let result = if path.starts_with("/api/") {
            handle_api(&bot, username, media_chat, &mut request, &path)
        } else {
            static_file(&request, &path, username)
        };
        respond(request,&path,result);
    }
    Ok(())
}

fn respond(request: Request,path: &str,result: HttpResult) {
    let (status, content_type, body) = result;
    let preview = path == "/motion/react.html" || (path.starts_with("/motion/native/") && path.ends_with(".html"));
    let gallery = matches!(path, "/motion" | "/motion/" | "/motion/index.html");
    let policy = if preview {
        "sandbox allow-scripts allow-forms; default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; font-src 'self'; base-uri 'none'; form-action 'none'"
    } else if gallery {
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'"
    } else {
        "default-src 'none'; script-src 'self' https://telegram.org; style-src 'self'; img-src 'self'; connect-src 'self' https://data-api.binance.vision https://api.coingecko.com; base-uri 'none'; form-action 'none'"
    };
    let mut response = Response::from_data(body).with_status_code(StatusCode(status))
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("Referrer-Policy", "no-referrer"))
        .with_header(header("Content-Security-Policy", policy));
    if path.starts_with("/motion/bundles/") || path.ends_with(".woff2") {
        // A sandboxed preview has an opaque origin. Its ES modules are public static assets.
        response.add_header(header("Access-Control-Allow-Origin", "*"));
    }
    if request.respond(response).is_err() { eprintln!("Mini App: клиент закрыл соединение."); }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("static HTTP header")
}

type HttpResult = (u16, &'static str, Vec<u8>);

fn json_response(status: u16, value: Value) -> HttpResult {
    (status, "application/json; charset=utf-8", value.to_string().into_bytes())
}

fn static_file(request: &Request, path: &str, username: &str) -> HttpResult {
    if request.method() != &Method::Get {
        return json_response(405, json!({"error":"Метод не поддерживается."}));
    }
    let (file, mime) = match path {
        "/" | "/index.html" => ("index.html", "text/html; charset=utf-8"),
        "/app.js" => ("app.js", "text/javascript; charset=utf-8"),
        "/style.css" => ("style.css", "text/css; charset=utf-8"),
        "/astral.png" => ("astral.png", "image/png"),
        "/coins.png" => ("coins.png", "image/png"),
        "/motion" | "/motion/" => ("motion/index.html", "text/html; charset=utf-8"),
        path if path.starts_with("/motion/") => match motion_asset(path) {
            Some(asset) => asset,
            None => return json_response(404, json!({"error":"Страница не найдена."})),
        },
        _ => return json_response(404, json!({"error":"Страница не найдена."})),
    };
    match std::fs::read(std::path::Path::new(STATIC).join(file)) {
        Ok(body) if file == "index.html" => (
            200, mime, String::from_utf8_lossy(&body).replace("__ASTRAL_BOT_USERNAME__", username).into_bytes()
        ),
        Ok(body) => (200, mime, body),
        Err(_) => json_response(404, json!({"error":"Страница не найдена."})),
    }
}

fn motion_asset(path: &str) -> Option<(&str, &'static str)> {
    let relative = path.strip_prefix('/')?;
    if !relative.split('/').all(|part| {
        !part.is_empty() && !part.starts_with('.') &&
            part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    }) {
        return None;
    }
    let mime = match relative.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "webp" => "image/webp",
        "wav" => "audio/wav",
        "woff2" => "font/woff2",
        _ => return None,
    };
    Some((relative, mime))
}

fn handle_api(bot: &Bot, username: &str, media_chat: Option<i64>, request: &mut Request, path: &str) -> HttpResult {
    if request.method() != &Method::Post {
        return json_response(405, json!({"error":"Метод не поддерживается."}));
    }
    let init = request.headers().iter().find(|header| header.field.equiv("X-Telegram-Init-Data"))
        .map(|header| header.value.as_str()).unwrap_or("").to_owned();
    let uid = match now().and_then(|time| validate_init(&init, &bot.api.token, time)) {
        Ok(uid) => uid,
        Err(_) => return json_response(401, json!({"error":"Открой Mini App из Telegram или перезапусти его для входа."})),
    };
    let mut bytes = Vec::new();
    if request.as_reader().take(MAX_REQUEST + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > MAX_REQUEST {
        return json_response(400, json!({"error":"Запрос слишком большой."}));
    }
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return json_response(400, json!({"error":"Запрос не читается."}));
    };
    if path.starts_with("/api/auth/") {
        return match pin_auth(bot, uid, &init, path, &body) {
            Ok(response) => response,
            Err(error) => {
                eprintln!("PIN auth: {error}");
                json_response(503, json!({"error":"Вход временно недоступен. Попробуй ещё раз."}))
            }
        };
    }
    let session = request.headers().iter().find(|header| header.field.equiv("X-Astral-Session"))
        .map(|header| header.value.as_str()).unwrap_or("");
    if !check_pin_session(&bot.master, uid, &init, session, now().unwrap_or(u32::MAX)) {
        return json_response(403, json!({"error":"Введи PIN для доступа к кошельку."}));
    }
    let result = match path {
        "/api/wallet" => wallet_state(bot, uid),
        "/api/portfolio" => portfolio(bot, uid),
        "/api/history" => history(bot, uid, &body),
        "/api/receive" => receive(bot, uid, &body),
        "/api/prepare" => prepare(bot, username, uid, &body),
        "/api/quote" => quote(bot, &body),
        "/api/share" => share(bot, username, media_chat, uid, &body),
        _ => return json_response(404, json!({"error":"Запрос не найден."})),
    };
    match result {
        Ok(value) => json_response(200, value),
        Err(error) => json_response(400, json!({"error":error.to_string()})),
    }
}

pub(crate) fn registered(db: &Connection, uid: i64) -> Result<bool> {
    Ok(db.query_row("SELECT EXISTS(SELECT 1 FROM wallet_registration WHERE uid=?)", [uid], |row| row.get(0))?)
}

fn pin_mac(master: &[u8], uid: i64, pin: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(master).expect("HMAC accepts any key size");
    mac.update(b"astral-pin-v1");
    mac.update(&uid.to_be_bytes());
    mac.update(pin.as_bytes());
    mac
}

fn session_mac(master: &[u8], uid: i64, init: &str, expiry: u32) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(master).expect("HMAC accepts any key size");
    mac.update(b"astral-pin-session-v1");
    mac.update(&uid.to_be_bytes());
    mac.update(&expiry.to_be_bytes());
    mac.update(init.as_bytes());
    mac
}

fn check_pin_session(master: &[u8], uid: i64, init: &str, session: &str, time: u32) -> bool {
    let Some((expiry, signature)) = session.split_once('.') else { return false };
    let Ok(expiry) = expiry.parse() else { return false };
    if time >= expiry || signature.len() != 43 { return false }
    let Ok(signature) = URL_SAFE_NO_PAD.decode(signature) else { return false };
    session_mac(master, uid, init, expiry).verify_slice(&signature).is_ok()
}

fn pin_auth(bot: &Bot, uid: i64, init: &str, path: &str, body: &Value) -> Result<HttpResult> {
    let fail = |status, message| json_response(status, json!({"error":message}));
    let record = bot.db.query_row(
        "SELECT pin_mac, failed_attempts, retry_after, pin_length FROM wallet_registration WHERE uid=?", [uid],
        |r| Ok((r.get::<_,Vec<u8>>(0)?, r.get::<_,u32>(1)?, r.get::<_,u32>(2)?, r.get::<_,usize>(3)?)),
    ).optional()?;
    if path == "/api/auth/status" {
        return Ok(json_response(200, json!({"registered":record.is_some(),"pinLength":record.as_ref().map_or(4, |row| row.3)})));
    }
    if !matches!(path, "/api/auth/register" | "/api/auth/unlock" | "/api/auth/change") {
        return Ok(fail(404, "Запрос не найден."));
    }
    let pin = body["pin"].as_str().unwrap_or("");
    let time = now()?;
    let changing = path == "/api/auth/change";
    if path == "/api/auth/register" || changing {
        if pin.len() != 4 || !pin.bytes().all(|digit| digit.is_ascii_digit()) {
            return Ok(fail(400, "PIN должен состоять из четырёх цифр."));
        }
        if body["confirmation"].as_str() != Some(pin) {
            return Ok(fail(400, "PIN-коды не совпадают."));
        }
        if pin.bytes().all(|digit| digit == pin.as_bytes()[0]) || matches!(pin, "1234" | "4321" | "1212") {
            return Ok(fail(400, "Выбери менее предсказуемый PIN-код."));
        }
    }
    if path == "/api/auth/register" {
        let digest = pin_mac(&bot.master, uid, pin).finalize().into_bytes();
        let inserted = bot.db.execute("INSERT OR IGNORE INTO wallet_registration(uid,pin_mac,pin_length) VALUES (?,?,4)",
            params![uid, digest.as_slice()])?;
        if inserted == 0 { return Ok(fail(409, "Ты уже зарегистрирован. Введи свой PIN.")); }
    } else {
        let Some((digest, failures, retry_after, length)) = record else {
            return Ok(fail(409, "Сначала зарегистрируйся и задай PIN."));
        };
        if changing && length != 6 { return Ok(fail(409, "Введи свой четырёхзначный PIN.")); }
        let previous = if changing { body["previous"].as_str().unwrap_or("") } else { pin };
        if previous.len() != length || !previous.bytes().all(|digit| digit.is_ascii_digit()) {
            return Ok(fail(400, "Проверь длину PIN-кода."));
        }
        if retry_after > time {
            return Ok(json_response(429, json!({"error":format!("Повтори через {} сек.", retry_after - time)})));
        }
        if pin_mac(&bot.master, uid, previous).verify_slice(&digest).is_err() {
            let failures = if retry_after > 0 { 1 } else { failures.saturating_add(1) };
            let retry_after = if failures >= 5 { time.saturating_add(300) } else { 0 };
            bot.db.execute("UPDATE wallet_registration SET failed_attempts=?, retry_after=? WHERE uid=?",
                params![failures, retry_after, uid])?;
            return Ok(if retry_after > 0 { fail(429, "Слишком много попыток. Повтори через 5 минут.") }
                else { fail(403, "Неверный PIN.") });
        }
        if changing {
            let new_digest = pin_mac(&bot.master, uid, pin).finalize().into_bytes();
            bot.db.execute("UPDATE wallet_registration SET pin_mac=?, pin_length=4, failed_attempts=0, retry_after=0 WHERE uid=?",
                params![new_digest.as_slice(), uid])?;
        } else {
        bot.db.execute("UPDATE wallet_registration SET failed_attempts=0, retry_after=0 WHERE uid=?", [uid])?;
            if length == 6 { return Ok(json_response(200, json!({"upgrade":true}))); }
        }
    }
    let expiry = time.saturating_add(SESSION_AGE);
    let signature = URL_SAFE_NO_PAD.encode(session_mac(&bot.master, uid, init, expiry).finalize().into_bytes());
    Ok(json_response(200, json!({"session":format!("{expiry}.{signature}")})))
}

fn validate_init(data: &str, token: &str, time: u32) -> Result<i64> {
    ensure!(!data.is_empty() && data.len() <= MAX_REQUEST as usize, "Некорректная сессия.");
    let query = reqwest::Url::parse(&format!("https://telegram.invalid/?{data}"))?;
    let mut fields = BTreeMap::new();
    for (key, value) in query.query_pairs() {
        ensure!(fields.insert(key.into_owned(), value.into_owned()).is_none(), "Повтор поля сессии.");
    }
    let signature = fields.remove("hash").context("Нет подписи Telegram.")?;
    ensure!(signature.len() == 64 && signature.bytes().all(|byte| byte.is_ascii_hexdigit()), "Некорректная подпись.");
    let expected = (0..64).step_by(2)
        .map(|offset| u8::from_str_radix(&signature[offset..offset + 2], 16))
        .collect::<std::result::Result<Vec<_>,_>>()?;
    let mut secret = Hmac::<Sha256>::new_from_slice(b"WebAppData")?;
    secret.update(token.as_bytes());
    let mut check = Hmac::<Sha256>::new_from_slice(&secret.finalize().into_bytes())?;
    for (index, (key, value)) in fields.iter().enumerate() {
        if index > 0 { check.update(b"\n"); }
        check.update(key.as_bytes());
        check.update(b"=");
        check.update(value.as_bytes());
    }
    check.verify_slice(&expected).context("Неверная подпись Telegram.")?;
    let issued: u32 = fields.get("auth_date").context("Нет времени входа.")?.parse()?;
    ensure!(issued <= time.saturating_add(60) && time.saturating_sub(issued) <= SESSION_AGE, "Сессия истекла.");
    let user: Value = serde_json::from_str(fields.get("user").context("Telegram не передал пользователя.")?)?;
    let uid = user["id"].as_i64().context("Пользователь не найден.")?;
    ensure!(uid > 0, "Некорректный пользователь.");
    Ok(uid)
}

fn text<'a>(body: &'a Value, key: &str) -> Result<&'a str> {
    body[key].as_str().map(str::trim).filter(|value| !value.is_empty())
        .with_context(|| format!("Заполни поле «{key}»."))
}

fn selection(body: &Value) -> Result<(Asset, Network)> {
    let asset = Asset::parse(text(body,"asset")?).context("Валюта не поддерживается.")?;
    let network = Network::parse(text(body,"network")?).context("Выбери сеть.")?;
    ensure!(asset.supports(network), "Валюта не поддерживается в выбранной сети.");
    Ok((asset,network))
}

fn wallet_state(bot: &Bot, uid: i64) -> Result<Value> {
    let owner = wallet::wallet(&bot.master, bot.bot_id, uid)?.address;
    let address = owner.to_base64_url_flags(true,false);
    let gram = bot.api.info(&address).and_then(|info| integer(&info["balance"]))
        .ok().map(|balance| display(balance, Asset::Gram));
    let usdt = bot.api.usdt_wallet(&owner).ok().map(|wallet|
        display(wallet.map_or(0, |(_,balance)| balance), Asset::Usdt));
    let mut query = bot.db.prepare("SELECT id,asset,network,amount,state FROM withdrawals WHERE uid=? ORDER BY rowid DESC LIMIT 25")?;
    let history = query.query_map([uid], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_,String>(1)?, row.get::<_,String>(2)?, row.get::<_,i64>(3)?,row.get::<_,String>(4)?))
    })?;
    let operations = history.map(|row| -> Result<Value> {
        let (id,symbol,network,amount,state) = row?;
        let asset = Asset::parse(&symbol).context("Неизвестная валюта.")?;
        Ok(json!({"id":id,"asset":symbol,"network":network,"amount":display(amount,asset),"state":state}))
    }).collect::<Result<Vec<_>>>()?;
    let active_checks: i64 = bot.db.query_row(
        "SELECT count(*) FROM checks WHERE creator=? AND state='active' AND expires>=?", params![uid,now()?], |row| row.get(0))?;
    Ok(json!({"address":address,"balances":{"GRAM":gram,"USDT":usdt},"operations":operations,"activeChecks":active_checks}))
}

fn portfolio(bot: &Bot, uid: i64) -> Result<Value> {
    let master = &bot.master;
    let bot_id = bot.bot_id;
    let mut networks = json!({});
    std::thread::scope(|scope| {
        let supported = [Network::Bitcoin, Network::Ethereum, Network::Solana, Network::Tron, Network::Bsc, Network::Avalanche, Network::Celo, Network::Kaia, Network::Kava, Network::Polygon, Network::Berachain, Network::Sei, Network::Plasma];
        for batch in supported.chunks(5) {
            let jobs: Vec<_> = batch.iter().copied().map(|net| {
                (net, scope.spawn(move || net.invoke(json!({"action":"overview","asset":net.fee_coin()}),master,bot_id,uid)))
            }).collect();
            for (net, job) in jobs {
                let data = job.join().ok().and_then(Result::ok);
                let mut balances = json!({});
                for sym in [net.fee_coin(), "USDT"] {
                    if net == Network::Bitcoin && sym == "USDT" { continue; }
                    let amount = data.as_ref().and_then(|d| d["balances"][sym].as_str())
                        .and_then(|v| v.parse::<i64>().ok()).filter(|n| *n>=0);
                    balances[sym] = json!(amount.map(|n| display(n, Asset::parse(sym).unwrap())));
                }
                if let Some(value) = data.as_ref().and_then(|d| d["exactNative"].as_str()) {
                    balances[net.fee_coin()] = json!(value);
                }
                networks[net.id()] = balances;
            }
        }
    });
    Ok(networks)
}

fn history(bot: &Bot, uid: i64, body: &Value) -> Result<Value> {
    let search = body["search"].as_str().unwrap_or("").trim().trim_start_matches('#').to_lowercase();
    ensure!(search.len() <= 256, "Слишком длинный запрос.");
    let offset = body["offset"].as_u64().unwrap_or(0).min(i64::MAX as u64) as i64;
    let filter = body["filter"].as_str().unwrap_or("all");
    let mut q = bot.db.prepare("WITH records AS (
        SELECT w.id,w.asset,w.network,w.amount,w.dest,w.tx_hash,w.state,
            CASE WHEN c.slot IS NULL THEN 'withdrawal' ELSE 'check' END kind,
            coalesce(c.reference,i.reference,'') ref,w.rowid ordering
        FROM withdrawals w LEFT JOIN checks c ON c.creator=w.uid AND c.slot=w.id
        LEFT JOIN invoice_drafts i ON i.payer=w.uid AND i.withdrawal=w.id WHERE w.uid=?1
        UNION ALL SELECT c.slot,'USDT','ton',c.amount,coalesce(w.dest,''),w.tx_hash,
            coalesce(w.state, CASE WHEN c.state='active' AND c.expires<?5 THEN 'expired' ELSE c.state END),
            'check',c.reference,c.rowid FROM checks c LEFT JOIN withdrawals w ON w.uid=c.creator AND w.id=c.slot
            WHERE (c.creator=?1 AND w.id IS NULL) OR (c.claimant=?1 AND c.creator<>?1))
        SELECT id,asset,network,amount,dest,tx_hash,state,kind FROM records
        WHERE (instr(lower(asset||' '||network||' '||dest||' '||id||' '||ref||' '||coalesce(tx_hash,'')),?2)>0)
        AND (?3='all' OR (?3='pending' AND state IN ('active','draft','signed')) OR (?3='sent' AND state='sent'))
        ORDER BY ordering DESC,id DESC LIMIT 51 OFFSET ?4")?;
    let rows = q.query_map(params![uid,search,filter,offset,now()?], |r| {
        let symbol: String = r.get(1)?;
        let amount: i64 = r.get(3)?;
        Ok(json!({"id":r.get::<_,i64>(0)?.to_string(),"asset":symbol,"network":r.get::<_,String>(2)?,
            "amount":Asset::parse(&symbol).map(|a| display(amount,a)), "destination":r.get::<_,String>(4)?,
            "hash":r.get::<_,Option<String>>(5)?,"state":r.get::<_,String>(6)?,"kind":r.get::<_,String>(7)?}))
    })?;
    let mut items = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let more = items.len()>50;
    items.truncate(50);
    Ok(json!({"items":items,"more":more}))
}

fn receive(bot: &Bot, uid: i64, body: &Value) -> Result<Value> {
    let (asset,network) = selection(body)?;
    let input = if asset == Asset::Usdt { format!("receive-usdt:{}",network.id()) } else { format!("receive:{}",network.id()) };
    match bot.handle(uid, 0, &input)? {
        View::Receive {address,balance,..} => Ok(json!({"address":address,"balance":balance})),
        _ => anyhow::bail!("Не удалось получить адрес."),
    }
}

fn ton_fee(bot: &Bot, uid: i64, dest: &str, amount: i64, asset: Asset) -> Result<Value> {
    use tonlib_core::{cell::{BagOfCells,CellBuilder,Cell},wallet::version_helper::VersionHelper};
    use base64::engine::general_purpose::STANDARD;
    let wallet = wallet::wallet(&bot.master,bot.bot_id,uid)?;
    let source = wallet.address.to_base64_url_flags(true,false);
    let (seq,deploy) = crate::seqno(&bot.api.info(&source)?)?;
    let (recipient,bounce) = wallet::recipient(dest)?;
    let (to,bounce,value,payload) = if asset==Asset::Gram {
        (recipient,bounce,amount as u64,CellBuilder::new().build()?.to_arc())
    } else {
        let (jetton,_) = bot.api.usdt_wallet(&wallet.address)?.context("Нет кошелька USDT.")?;
        (jetton,true,crate::JETTON_GAS,wallet::jetton_transfer_payload(&wallet.address,&recipient,amount as u64,1)?)
    };
    let body = wallet::transfer_body(&wallet,&to,bounce,value,payload,seq,now()?+180)?;
    let encode = |c: Cell| -> Result<String> { Ok(STANDARD.encode(BagOfCells::from_root(c).serialize(true)?)) };
    let mut args = json!({"address":source,"ignore_chksig":true,
        "body":encode(VersionHelper::sign_msg(wallet.version,&body,&[0;64])?)?});
    if deploy {
        args["init_code"] = json!(encode(VersionHelper::get_code(wallet.version)?.as_ref().clone())?);
        args["init_data"] = json!(encode(VersionHelper::get_data(wallet.version,&wallet.key_pair,wallet.wallet_id)?)?);
    }
    let result = bot.api.call("estimateFee",args,true)?;
    let mut fee = 0i64;
    for field in ["in_fwd_fee","storage_fee","gas_fee","fwd_fee"] {
        let cost = integer(&result["source_fees"][field])?;
        ensure!(cost>=0,"Некорректная комиссия.");
        fee=fee.checked_add(cost).context("Некорректная комиссия.")?;
    }
    Ok(json!({"asset":"GRAM","amount":display(fee,Asset::Gram),
        "attached":if asset==Asset::Usdt {Some(display(crate::JETTON_GAS as i64,Asset::Gram))} else {None}}))
}

fn prepare(bot: &Bot, username: &str, uid: i64, body: &Value) -> Result<Value> {
    let (asset,network) = selection(body)?;
    let amount = amount_units(&text(body,"amount")?.replace(',',"."),asset)?;
    ensure!(amount>0 && amount.checked_add(RESERVE).is_some(), "Проверь сумму.");
    let destination = text(body,"destination")?;
    ensure!(destination.len() <= 128, "Проверь адрес получателя.");
    let owner = wallet::wallet(&bot.master,bot.bot_id,uid)?;
    if network == Network::Ton {
        ensure!(wallet::recipient(destination)?.0 != owner.address, "Укажи адрес другого кошелька.");
    } else {
        let validated = bot.chain(uid,network,asset,json!({"action":"validate","destination":destination}))?;
        let account = bot.chain(uid,network,asset,json!({"action":"account"}))?;
        ensure!(validated["address"] != account["address"],"Укажи адрес другого кошелька.");
    }
    let fee = if network == Network::Ton {
        let reserve = RESERVE + if asset == Asset::Usdt { crate::JETTON_GAS as i64 } else { 0 };
        ton_fee(bot,uid,destination,amount,asset).unwrap_or_else(|_| json!({"amount":display(reserve,Asset::Gram),"asset":"GRAM","budget":true}))
    } else {
        let quote = bot.chain(uid,network,asset,json!({"action":"estimate","destination":destination,"amount":amount.to_string()}))?;
        json!({"amount":quote["fee"],"asset":network.fee_coin(),"budget":false})
    };
    let mut random = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    let reference: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let time = now()?;
    bot.db.execute("DELETE FROM mini_withdrawal_intents WHERE expires<?",[time])?;
    bot.db.execute("INSERT INTO mini_withdrawal_intents(reference,uid,asset,network,amount,destination,expires) VALUES(?,?,?,?,?,?,?)",
        params![reference,uid,asset.symbol(),network.id(),amount,destination,time.saturating_add(INTENT_AGE)])?;
    Ok(json!({"url":format!("https://t.me/{username}?start=w_{reference}"),"fee":fee}))
}

pub fn open_intent(bot: &Bot, uid: i64, id: i64, reference: &str) -> Result<View> {
    ensure!(reference.len()==32 && reference.bytes().all(|byte| byte.is_ascii_hexdigit()), "Неверная ссылка на перевод.");
    let db = bot.db.unchecked_transaction()?;
    let intent: Option<(String,String,i64,String)> = db.query_row(
        "SELECT asset,network,amount,destination FROM mini_withdrawal_intents WHERE reference=? AND uid=? AND expires>=?",
        params![reference,uid,now()?], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional()?;
    let (asset,network,amount,destination) = intent.context("Ссылка истекла или уже использована.")?;
    if let Some(job) = latest(&db,uid)? {
        if matches!(job.state.as_str(),"draft"|"signed") || job.id>=id { return Ok(crate::job_view(&job)); }
    }
    let asset = Asset::parse(&asset).context("Валюта не поддерживается.")?;
    let network = Network::parse(&network).context("Сеть не поддерживается.")?;
    ensure!(asset.supports(network),"Валюта не поддерживается в выбранной сети.");
    let owner = wallet::wallet(&bot.master,bot.bot_id,uid)?;
    let view = bot.draft(uid,id,asset,network,amount,&destination,&owner.address)?;
    db.execute("DELETE FROM mini_withdrawal_intents WHERE reference=?",[reference])?;
    db.commit()?;
    Ok(view)
}

fn quote(bot: &Bot, body: &Value) -> Result<Value> {
    let from = Asset::parse(text(body,"asset")?).context("Выбери валюту.")?;
    ensure!(matches!(from,Asset::Gram|Asset::Usdt),"Доступна пара GRAM ↔ USDT в TON.");
    let amount = amount_units(&text(body,"amount")?.replace(',',"."),from)?;
    ensure!(amount>0,"Проверь сумму.");
    let quote = bot.swap_quote(from,amount)?;
    Ok(json!({
        "quote":quote.text(),
        "from":quote.from,"to":quote.to,"input":quote.input,"output":quote.output,
        "minimum":quote.minimum,"fee":quote.fee,"networkBudget":quote.network_budget
    }))
}

fn share(bot: &Bot, username: &str, media_chat: Option<i64>, uid: i64, body: &Value) -> Result<Value> {
    let kind = text(body,"kind")?;
    ensure!(matches!(kind, "check"|"invoice"),"Выбери чек или счёт.");
    let amount_text = text(body,"amount")?;
    let amount = inline_payments::parse_amount(amount_text).context("Проверь сумму USDT.")?;
    let banner = if kind=="check" { media_chat.and_then(|chat| bot.api.upload_check_banner(chat,amount).ok()) } else {None};
    let mut random = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut random)?;
    let key: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    let items = inline_payments::results(&bot.master,bot.bot_id,username,uid,amount_text,&key,now()?,banner.as_deref());
    let result = if kind == "check" {&items[0]} else {&items[1]};
    let prepared = bot.api.call("savePreparedInlineMessage",json!({
        "user_id":uid,"result":result,"allow_user_chats":true,"allow_group_chats":true,"allow_channel_chats":true
    }),false)?;
    let id = prepared["id"].as_str().context("Telegram не подготовил сообщение.")?;
    let reference = result["id"].as_str().context("Не удалось создать ссылку.")?;
    Ok(json!({"messageId":id,"url":format!("https://t.me/{username}?start={reference}")}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_pin_rate_limit_and_session_binding() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("schema.sql"))?;
        let bot = Bot {
            api: Api {
                client: reqwest::blocking::Client::new(), token: String::new(),
                rpc_key: String::new(), next_rpc: Default::default(),
            },
            db, master: vec![4; 32], bot_id: 1,
            withdrawal_steps: Default::default(), panels: Default::default(),
        };
        let register = "/api/auth/register";
        let unlock = "/api/auth/unlock";
        assert!(!registered(&bot.db, 12)?);
        assert_eq!(pin_auth(&bot, 12, "init", register, &json!({"pin":"9812","confirmation":"9813"}))?.0, 400);
        let request = json!({"pin":"9812","confirmation":"9812"});
        let (status, _, body) = pin_auth(&bot, 12, "init", register, &request)?;
        assert_eq!(status, 200);
        assert!(registered(&bot.db, 12)?);
        let response: Value = serde_json::from_slice(&body)?;
        let session = response["session"].as_str().context("missing PIN session")?;
        assert!(check_pin_session(&bot.master, 12, "init", session, now()?));
        assert!(!check_pin_session(&bot.master, 13, "init", session, now()?));
        assert!(!check_pin_session(&bot.master, 12, "other-init", session, now()?));
        assert!(!check_pin_session(&bot.master, 12, "init", session, now()?.saturating_add(SESSION_AGE)));
        assert_eq!(pin_auth(&bot, 12, "init", register, &request)?.0, 409);
        for _ in 0..4 {
            assert_eq!(pin_auth(&bot, 12, "init", unlock, &json!({"pin":"9813"}))?.0, 403);
        }
        assert_eq!(pin_auth(&bot, 12, "init", unlock, &json!({"pin":"9813"}))?.0, 429);
        assert_eq!(pin_auth(&bot, 12, "init", unlock, &request)?.0, 429);
        bot.db.execute("UPDATE wallet_registration SET retry_after=1 WHERE uid=12", [])?;
        assert_eq!(pin_auth(&bot, 12, "init", unlock, &request)?.0, 200);
        let legacy = pin_mac(&bot.master, 13, "981204").finalize().into_bytes();
        bot.db.execute("INSERT INTO wallet_registration(uid,pin_mac) VALUES (?,?)", params![13, legacy.as_slice()])?;
        let (_, _, body) = pin_auth(&bot, 13, "init", unlock, &json!({"pin":"981204"}))?;
        assert_eq!(serde_json::from_slice::<Value>(&body)?, json!({"upgrade":true}));
        let change = "/api/auth/change";
        assert_eq!(pin_auth(&bot, 13, "init", change, &json!({"pin":"9812","confirmation":"9812","previous":"981205"}))?.0, 403);
        assert_eq!(pin_auth(&bot, 13, "init", change, &json!({"pin":"9812","confirmation":"9812","previous":"981204"}))?.0, 200);
        assert_eq!(pin_auth(&bot, 13, "init", unlock, &request)?.0, 200);
        assert_eq!(pin_auth(&bot, 13, "init", unlock, &json!({"pin":"981204"}))?.0, 400);
        Ok(())
    }

    #[test]
    fn telegram_signature_and_expiry_are_checked() -> Result<()> {
        let token = "test-token";
        let check_parts = "auth_date=1000\nuser={\"id\":123}";
        let mut secret = Hmac::<Sha256>::new_from_slice(b"WebAppData")?;
        secret.update(token.as_bytes());
        let mut mac = Hmac::<Sha256>::new_from_slice(&secret.finalize().into_bytes())?;
        mac.update(check_parts.as_bytes());
        let hash: String = mac.finalize().into_bytes().iter().map(|byte| format!("{byte:02x}")).collect();
        let init = format!("auth_date=1000&user=%7B%22id%22%3A123%7D&hash={hash}");
        assert_eq!(validate_init(&init,token,1010)?,123);
        assert!(validate_init(&init.replace("123","124"),token,1010).is_err());
        assert!(validate_init(&init,token,3000).is_err());
        assert!(validate_init(&format!("{init}&auth_date=1000"),token,1010).is_err());
        Ok(())
    }
}
