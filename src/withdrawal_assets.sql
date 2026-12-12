BEGIN IMMEDIATE;
ALTER TABLE withdrawals RENAME TO withdrawals_previous;
CREATE TABLE withdrawals (
 uid INTEGER NOT NULL, id INTEGER NOT NULL, dest TEXT NOT NULL, amount INTEGER NOT NULL CHECK(amount>0),
 state TEXT NOT NULL CHECK(state IN ('draft','signed','sent','cancelled','expired','failed')),
 seq INTEGER, expires INTEGER, boc TEXT, body_hash TEXT, tx_hash TEXT,
 asset TEXT NOT NULL DEFAULT 'GRAM',
 network TEXT NOT NULL DEFAULT 'ton',
 CHECK ((asset='GRAM' AND network='ton') OR
        (asset='BTC' AND network='bitcoin') OR
        (asset='BNB' AND network='bsc') OR
        (asset='AVAX' AND network='avalanche') OR
        (asset='CELO' AND network='celo') OR
        (asset='KAIA' AND network='kaia') OR
        (asset='KAVA' AND network='kava') OR
        (asset='POL' AND network='polygon') OR
        (asset='BERA' AND network='berachain') OR
        (asset='SEI' AND network='sei') OR
        (asset='XPL' AND network='plasma') OR
        (asset='ETH' AND network='ethereum') OR
        (asset='SOL' AND network='solana') OR
        (asset='TRX' AND network='tron') OR
        (asset='USDT' AND network IN ('ton','tron','ethereum','solana','bsc','avalanche','celo','kaia','kava','polygon','berachain','sei','plasma'))),
 PRIMARY KEY(uid,id)
);
INSERT INTO withdrawals(uid,id,dest,amount,state,seq,expires,boc,body_hash,tx_hash,asset,network)
 SELECT uid,id,dest,amount,state,seq,expires,boc,body_hash,tx_hash,asset,network FROM withdrawals_previous;
DROP TABLE withdrawals_previous;
CREATE UNIQUE INDEX active_withdrawal ON withdrawals(uid) WHERE state IN ('draft','signed');
COMMIT;
