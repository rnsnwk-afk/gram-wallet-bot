use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::Sha256;

use crate::{amount_units, display, Asset};

const LINK_PREFIX: &str = "pay_";
const DATA_LEN: usize = 21;
const TAG_LEN: usize = 16;
const LINK_TTL_SECONDS: u32 = 86_400;

#[derive(Clone, Copy)]
pub enum Kind {
    Check = 1,
    Invoice = 2,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self { Self::Check => "Чек", Self::Invoice => "Счёт" }
    }

    fn create(self) -> &'static str {
        match self { Self::Check => "Создать чек", Self::Invoice => "Создать счёт" }
    }
}

pub fn parse_amount(query: &str) -> Option<i64> {
    let uppercase = query.trim().to_ascii_uppercase();
    let input = uppercase.strip_suffix("USDT").unwrap_or(&uppercase).trim()
        .trim_start_matches('$').trim()
        .trim_end_matches('$').trim();
    amount_units(&input.replace(',', "."), Asset::Usdt).ok().filter(|amount| *amount > 0)
}

fn tag(key: &[u8], bot_id: i64, payload: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(b"astral-inline-payment-draft-v1");
    mac.update(&bot_id.to_be_bytes());
    mac.update(payload);
    mac
}

const INVOICE_PREFIX: &str = "i_";
const CHECK_PREFIX: &str = "c_";
const INVOICE_DATA: usize = 27;

pub struct Invoice {
    pub recipient: i64,
    pub amount: i64,
    pub expires: u32,
}

fn invoice_mac(key: &[u8], bot_id: i64, domain: &[u8], data: &[u8]) -> Hmac<Sha256> {
    let mut mac = tag(key, bot_id, b"");
    mac.update(domain);
    mac.update(data);
    mac
}

fn payment_link(key: &[u8], bot_id: i64, prefix: &str, creator: i64, amount: i64, now: u32, query_id: &str) -> String {
    let nonce = invoice_mac(key, bot_id, b"nonce", query_id.as_bytes()).finalize().into_bytes();
    let mask = invoice_mac(key, bot_id, b"recipient", &nonce[..7]).finalize().into_bytes();
    let mut data = Vec::with_capacity(INVOICE_DATA + TAG_LEN);
    data.extend(&nonce[..7]);
    data.extend(creator.to_be_bytes().iter().zip(mask.iter()).map(|(byte, mask)| byte ^ mask));
    data.extend(amount.to_be_bytes());
    data.extend(now.saturating_add(LINK_TTL_SECONDS).to_be_bytes());
    let signature = invoice_mac(key, bot_id, prefix.as_bytes(), &data).finalize().into_bytes();
    data.extend(&signature[..TAG_LEN]);
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(data))
}

pub fn open_check(key: &[u8], bot_id: i64, reference: &str) -> Result<Invoice> {
    open_payment(key, bot_id, reference, CHECK_PREFIX)
}

pub fn open_invoice(key: &[u8], bot_id: i64, reference: &str) -> Result<Invoice> {
    open_payment(key, bot_id, reference, INVOICE_PREFIX)
}

fn open_payment(key: &[u8], bot_id: i64, reference: &str, prefix: &str) -> Result<Invoice> {
    let encoded = reference.strip_prefix(prefix).context("Некорректная ссылка на счёт.")?;
    let data = URL_SAFE_NO_PAD.decode(encoded).context("Некорректная ссылка на счёт.")?;
    ensure!(data.len() == INVOICE_DATA + TAG_LEN, "Некорректная ссылка на счёт.");
    let (payload, signature) = data.split_at(INVOICE_DATA);
    invoice_mac(key, bot_id, prefix.as_bytes(), payload).verify_truncated_left(signature).context("Ссылка на счёт недействительна.")?;
    let mask = invoice_mac(key, bot_id, b"recipient", &payload[..7]).finalize().into_bytes();
    let mut user = [0; 8];
    for ((byte, masked), mask) in user.iter_mut().zip(&payload[7..15]).zip(mask.iter()) {
        *byte = masked ^ mask;
    }
    let invoice = Invoice {
        recipient: i64::from_be_bytes(user),
        amount: i64::from_be_bytes(payload[15..23].try_into()?),
        expires: u32::from_be_bytes(payload[23..27].try_into()?),
    };
    ensure!(invoice.recipient > 0 && invoice.amount > 0, "Некорректный счёт.");
    Ok(invoice)
}

pub fn invoice_payment(db: &Connection, reference: &str) -> Result<Option<(i64, i64, String)>> {
    Ok(db.query_row("SELECT d.payer,d.withdrawal,w.state FROM invoice_drafts d
        JOIN withdrawals w ON w.uid=d.payer AND w.id=d.withdrawal
        WHERE d.reference=? AND d.reserved=1", [reference],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).optional()?)
}

// Called in the same transaction that commits the signed withdrawal.
pub fn lock_invoice(db: &Connection, reference: &str, payer: i64, withdrawal: i64) -> Result<()> {
    if let Some((old_payer, old_withdrawal, state)) = invoice_payment(db, reference)? {
        ensure!(matches!(state.as_str(), "failed" | "expired"), "Счёт уже оплачен или ожидает подтверждения.");
        db.execute("UPDATE invoice_drafts SET reserved=0 WHERE payer=? AND withdrawal=?", params![old_payer, old_withdrawal])?;
    }
    let changed = db.execute("UPDATE invoice_drafts SET reserved=1 WHERE payer=? AND withdrawal=? AND reference=?",
        params![payer, withdrawal, reference])?;
    ensure!(changed == 1, "Не удалось заблокировать повторную оплату счёта.");
    Ok(())
}

pub fn results(key: &[u8], bot_id: i64, username: &str, creator: i64, query: &str, query_id: &str, now: u32, banner_id: Option<&str>) -> Value {
    let Some(amount) = parse_amount(query) else { return json!([]); };
    let amount_text = display(amount, Asset::Usdt);
    Value::Array([Kind::Check, Kind::Invoice].into_iter().map(|kind| {
        let id = match kind {
            Kind::Check => payment_link(key, bot_id, CHECK_PREFIX, creator, amount, now, query_id),
            Kind::Invoice => payment_link(key, bot_id, INVOICE_PREFIX, creator, amount, now, query_id),
        };
        let url = format!("https://t.me/{username}?start={id}");
        let mut item = json!({
            "type": "article",
            "id": id,
            "title": format!("{} на {amount_text} USDT", kind.create()),
            "description": "Одноразовый чек · TON",
            "reply_markup": {"inline_keyboard": [[{"text": "Открыть чек", "url": url}]]}
        });
        if matches!(kind, Kind::Invoice) {
            item["description"] = json!("Оплата в USDT · TON");
            item["input_message_content"] = json!({"message_text": format!("Счёт на {amount_text} USDT · TON")});
            item["reply_markup"]["inline_keyboard"][0][0]["text"] = json!("Открыть счёт");
        } else if let (Kind::Check, Some(file_id)) = (kind, banner_id) {
            item["type"] = json!("photo");
            item["photo_file_id"] = json!(file_id);
            item["caption"] = json!("Чек AstralWallet");
        } else {
            item["input_message_content"] = json!({
                "message_text": format!("{} на {amount_text} USDT · TON", kind.title())
            });
        }
        item
    }).collect())
}

pub fn open(key: &[u8], bot_id: i64, parameter: &str, now: u32) -> Result<(Kind, i64)> {
    let encoded = parameter.strip_prefix(LINK_PREFIX).context("Неизвестная ссылка.")?;
    let data = URL_SAFE_NO_PAD.decode(encoded).context("Некорректная ссылка.")?;
    ensure!(data.len() == DATA_LEN + TAG_LEN, "Некорректная ссылка.");
    let (payload, signature) = data.split_at(DATA_LEN);
    tag(key, bot_id, payload).verify_truncated_left(signature).context("Ссылка недействительна.")?;
    let kind = match payload[0] {
        1 => Kind::Check,
        2 => Kind::Invoice,
        _ => anyhow::bail!("Неизвестный вид платежа."),
    };
    let amount = i64::from_be_bytes(payload[9..17].try_into()?);
    let expires = u32::from_be_bytes(payload[17..21].try_into()?);
    ensure!(expires >= now, "Ссылка на черновик истекла.");
    ensure!(amount > 0, "Некорректная сумма.");
    Ok((kind, amount))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_query_returns_two_signed_drafts() -> Result<()> {
        assert_eq!(parse_amount("5"), Some(5_000_000));
        assert_eq!(parse_amount("5,25 USDT"), Some(5_250_000));
        assert_eq!(parse_amount("$5"), Some(5_000_000));
        assert_eq!(parse_amount("0"), None);
        assert_eq!(parse_amount("1e3"), None);

        let key = [7; 32];
        let answers = results(&key, 123, "AstralWalletBot", 42, "5$", "telegram-query", 100, Some("example_photo_file_id"));
        assert_eq!(answers.as_array().unwrap().len(), 2);
        assert_eq!(answers[0]["title"], "Создать чек на 5 USDT");
        assert_eq!(answers[1]["title"], "Создать счёт на 5 USDT");
        assert_eq!(answers[0]["type"], "photo");
        assert_eq!(answers[0]["photo_file_id"], "example_photo_file_id");
        assert!(answers[0].get("input_message_content").is_none());
        assert_eq!(answers[1]["type"], "article");
        let invoice_id = answers[1]["id"].as_str().unwrap();
        assert!(format!("p:{invoice_id}").len() <= 64);
        let invoice = open_invoice(&key, 123, invoice_id)?;
        assert_eq!((invoice.recipient, invoice.amount), (42, 5_000_000));
        assert!(open_invoice(&key, 124, invoice_id).is_err());
        let id = answers[0]["id"].as_str().unwrap();
        assert!(id.len() <= 64);
        assert_eq!(open_check(&key, 123, id)?.amount, 5_000_000);
        assert_eq!(open_check(&key, 123, id)?.expires, 100 + LINK_TTL_SECONDS);
        assert!(open_check(&key, 124, id).is_err());
        assert!(open_invoice(&key, 123, &id.replacen("c_", "i_", 1)).is_err());
        Ok(())
    }
}
