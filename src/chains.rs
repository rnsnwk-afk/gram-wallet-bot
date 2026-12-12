use anyhow::{ensure, Context, Result};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use std::{io::Write, process::{Command, Stdio}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network { Ton, Tron, Ethereum, Solana, Bitcoin, Bsc, Avalanche, Celo, Kaia, Kava, Polygon, Berachain, Sei, Plasma }

impl Network {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ton" => Some(Self::Ton),
            "tron" => Some(Self::Tron),
            "ethereum" => Some(Self::Ethereum),
            "solana" => Some(Self::Solana),
            "bitcoin" => Some(Self::Bitcoin),
            "bsc" => Some(Self::Bsc),
            "avalanche" => Some(Self::Avalanche),
            "celo" => Some(Self::Celo),
            "kaia" => Some(Self::Kaia),
            "kava" => Some(Self::Kava),
            "polygon" => Some(Self::Polygon),
            "berachain" => Some(Self::Berachain),
            "sei" => Some(Self::Sei),
            "plasma" => Some(Self::Plasma),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Ton => "ton",
            Self::Tron => "tron",
            Self::Ethereum => "ethereum",
            Self::Solana => "solana",
            Self::Bitcoin => "bitcoin",
            Self::Bsc => "bsc",
            Self::Avalanche => "avalanche",
            Self::Celo => "celo",
            Self::Kaia => "kaia",
            Self::Kava => "kava",
            Self::Polygon => "polygon",
            Self::Berachain => "berachain",
            Self::Sei => "sei",
            Self::Plasma => "plasma",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Ton => "TON",
            Self::Tron => "TRON",
            Self::Ethereum => "Ethereum",
            Self::Solana => "Solana",
            Self::Bitcoin => "Bitcoin",
            Self::Bsc => "BNB Smart Chain (BEP-20)",
            Self::Avalanche => "Avalanche C-Chain",
            Self::Celo => "Celo",
            Self::Kaia => "Kaia",
            Self::Kava => "Kava EVM",
            Self::Polygon => "Polygon PoS",
            Self::Berachain => "Berachain",
            Self::Sei => "Sei EVM",
            Self::Plasma => "Plasma",
        }
    }

    pub fn fee_coin(self) -> &'static str {
        match self {
            Self::Ton => "GRAM",
            Self::Tron => "TRX",
            Self::Ethereum => "ETH",
            Self::Solana => "SOL",
            Self::Bitcoin => "BTC",
            Self::Bsc => "BNB",
            Self::Avalanche => "AVAX",
            Self::Celo => "CELO",
            Self::Kaia => "KAIA",
            Self::Kava => "KAVA",
            Self::Polygon => "POL",
            Self::Berachain => "BERA",
            Self::Sei => "SEI",
            Self::Plasma => "XPL",
        }
    }

    pub fn invoke(self, mut args: Value, master: &[u8], bot: i64, user: i64) -> Result<Value> {
        ensure!(self != Self::Ton, "Для этой сети используется кошелёк TON.");
        let mut key = Hmac::<Sha256>::new_from_slice(master)?;
        key.update(b"astral-wallet-mainnet-v1:");
        key.update(self.id().as_bytes());
        key.update(&bot.to_be_bytes());
        key.update(&user.to_be_bytes());
        let seed = key.finalize().into_bytes().iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        args["network"] = json!(self.id());
        args["seed"] = json!(seed);
        let mut child = Command::new("node")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/chains/usdt.mjs"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().context("Модуль сети не запустился.")?;
        child.stdin.take().context("Модуль сети не открыл ввод.")?.write_all(&serde_json::to_vec(&args)?)?;
        let output = child.wait_with_output()?;
        ensure!(output.status.success(), "Модуль сети завершился с ошибкой.");
        let value: Value = serde_json::from_slice(&output.stdout).context("Некорректный ответ модуля сети.")?;
        ensure!(value.get("result").is_some(), "{}", value["error"].as_str().unwrap_or("Ошибка сетевого запроса."));
        Ok(value["result"].clone())
    }
}
