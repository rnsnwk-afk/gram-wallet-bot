use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::SigningKey;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use tonlib_core::{
    cell::{BagOfCells, CellBuilder, ArcCell, Cell},
    message::{CommonMsgInfo, TonMessage, TransferMessage},
    types::TonAddress,
    wallet::{mnemonic::KeyPair, ton_wallet::TonWallet, wallet_version::WalletVersion},
};

pub fn wallet(master: &[u8], bot: i64, uid: i64) -> Result<TonWallet> {
    let mut mac = Hmac::<Sha256>::new_from_slice(master)?;
    mac.update(b"gram-mainnet-v1");
    mac.update(&bot.to_be_bytes());
    mac.update(&uid.to_be_bytes());
    let seed: [u8; 32] = mac.finalize().into_bytes().into();
    let key = SigningKey::from_bytes(&seed);
    let pair = KeyPair {
        public_key: key.verifying_key().to_bytes().to_vec(),
        secret_key: key.to_keypair_bytes().to_vec(),
    };
    Ok(TonWallet::new(WalletVersion::V4R2, pair)?)
}

pub fn recipient(text: &str) -> Result<(TonAddress, bool)> {
    let (address, non_bounce, test) = TonAddress::from_base64_url_flags(text)
        .or_else(|_| TonAddress::from_base64_std_flags(text))
        .context("Нужен полный адрес TON Mainnet с контрольной суммой.")?;
    ensure!(!test && address.workchain == 0, "Нужен адрес основной сети в основной рабочей цепочке.");
    Ok((address, !non_bounce))
}

pub fn sign(wallet: &TonWallet, dest: &str, amount: i64, seq: u32, expires: u32, deploy: bool) -> Result<(String,String)> {
    let (address, bounce) = recipient(dest)?;
    let payload = CellBuilder::new().build()?.to_arc();
    sign_message(wallet, &address, bounce, u64::try_from(amount)?, payload, seq, expires, deploy)
}

pub fn jetton_transfer_payload(owner: &TonAddress, destination: &TonAddress, amount: u64, query_id: u64) -> Result<ArcCell> {
    Ok(CellBuilder::new()
        .store_u32(32, 0x0f8a7ea5)?
        .store_u64(64, query_id)?
        .store_coins(&amount.into())?
        .store_address(destination)?
        .store_address(owner)?
        .store_bit(false)? // No custom payload.
        .store_coins(&1u64.into())?
        .store_bit(false)? // Empty inline forward payload.
        .build()?.to_arc())
}

pub fn sign_message(wallet: &TonWallet, address: &TonAddress, bounce: bool, amount: u64, payload: ArcCell, seq: u32, expires: u32, deploy: bool) -> Result<(String,String)> {
    let body = transfer_body(wallet,address,bounce,amount,payload,seq,expires)?;
    let signed = wallet.sign_external_body(&body)?;
    let hash = STANDARD.encode(signed.cell_hash().as_slice());
    let external = wallet.wrap_signed_body(signed, deploy)?;
    Ok((STANDARD.encode(BagOfCells::from_root(external).serialize(true)?),hash))
}

pub fn transfer_body(wallet: &TonWallet, address: &TonAddress, bounce: bool, amount: u64, payload: ArcCell, seq: u32, expires: u32) -> Result<Cell> {
    let mut info = CommonMsgInfo::new_default_internal(address, &amount.into());
    if let CommonMsgInfo::InternalMessage(ref mut msg) = info {
        msg.src = wallet.address.clone();
        msg.bounce = bounce;
    }
    let internal = TransferMessage::new(info, payload).build()?;
    Ok(wallet.create_external_body(expires, seq, [internal.to_arc()])?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_wallets_and_repeatable_signature() -> Result<()> {
        let master=[42;32];
        let sender=wallet(&master,1,10)?;
        let receiver=wallet(&master,1,11)?;
        assert_ne!(sender.address,receiver.address);
        assert_eq!(sender.address,wallet(&master,1,10)?.address);
        let dest=receiver.address.to_base64_url_flags(true,false);
        assert!(recipient(&receiver.address.to_base64_url_flags(true,true)).is_err());
        let first=sign(&sender,&dest,100_000_000,0,1_900_000_000,true)?;
        assert_eq!(first,sign(&sender,&dest,100_000_000,0,1_900_000_000,true)?);
        assert!(BagOfCells::parse_base64(&first.0)?.single_root().is_ok());
        Ok(())
    }
}
