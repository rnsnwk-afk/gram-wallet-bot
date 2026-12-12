PRAGMA journal_mode=WAL;
PRAGMA synchronous=FULL;
CREATE TABLE IF NOT EXISTS identity(bot INTEGER PRIMARY KEY, fingerprint TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS withdrawals(
 uid INTEGER NOT NULL, id INTEGER NOT NULL, dest TEXT NOT NULL, amount INTEGER NOT NULL CHECK(amount>0),
 state TEXT NOT NULL CHECK(state IN ('draft','signed','sent','cancelled','expired','failed')),
 seq INTEGER, expires INTEGER, boc TEXT, body_hash TEXT, tx_hash TEXT,
 PRIMARY KEY(uid,id)
);
CREATE UNIQUE INDEX IF NOT EXISTS active_withdrawal ON withdrawals(uid) WHERE state IN ('draft','signed');

CREATE TABLE IF NOT EXISTS invoice_drafts (
 payer INTEGER NOT NULL, withdrawal INTEGER NOT NULL, reference TEXT NOT NULL,
 reserved INTEGER NOT NULL DEFAULT 0 CHECK(reserved IN (0,1)),
 PRIMARY KEY(payer, withdrawal)
);
CREATE UNIQUE INDEX IF NOT EXISTS one_invoice_payment ON invoice_drafts(reference) WHERE reserved=1;

CREATE TABLE IF NOT EXISTS checks (
 reference TEXT PRIMARY KEY,
 creator INTEGER NOT NULL, slot INTEGER NOT NULL, amount INTEGER NOT NULL CHECK(amount>0), expires INTEGER NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('active','cancelled','signed')),
 claimant INTEGER,
 UNIQUE(creator, slot)
);
CREATE INDEX IF NOT EXISTS check_reserves ON checks(creator, expires) WHERE state='active';

CREATE TABLE IF NOT EXISTS mini_withdrawal_intents (
 reference TEXT PRIMARY KEY, uid INTEGER NOT NULL, amount INTEGER NOT NULL CHECK(amount>0),
 asset TEXT NOT NULL, network TEXT NOT NULL, destination TEXT NOT NULL, expires INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS wallet_registration (
 uid INTEGER PRIMARY KEY,
 pin_mac BLOB NOT NULL,
 pin_length INTEGER NOT NULL DEFAULT 6 CHECK(pin_length IN (4,6)),
 failed_attempts INTEGER NOT NULL DEFAULT 0,
 retry_after INTEGER NOT NULL DEFAULT 0
);
