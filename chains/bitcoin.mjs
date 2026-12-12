import { address, networks, payments, Psbt, Transaction } from 'bitcoinjs-lib';
import { ECPairFactory } from 'ecpair';
import * as secp256k1 from 'tiny-secp256k1';

const api = (process.env.BITCOIN_API_URL || 'https://mempool.space/api').replace(/\/$/, '');
const network = networks.bitcoin;
const genesis = '000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f';
const dust = 546n;
const signing = ECPairFactory(secp256k1);

function check(condition, message) {
    if (!condition) throw new Error(message);
}

function recipient(value) {
    try {
        const script = address.toOutputScript(value, network);
        return {value: address.fromOutputScript(script, network), script};
    } catch {
        throw new Error('Нужен адрес Bitcoin Mainnet. Адрес Lightning не поддерживается.');
    }
}

async function request(path, raw, missing = false) {
    const options = {signal: AbortSignal.timeout(5500)};
    if (raw) Object.assign(options, {method:'POST', headers:{'content-type':'text/plain'}, body:raw});
    const res = await fetch(api + path, options);
    if (res.status === 404 && missing) return null;
    check(res.ok, `Узел Bitcoin отклонил запрос (HTTP ${res.status}).`);
    return res.text();
}

function outputSize(script) {
    return 9 + script.length;
}

async function prepare(key, account, destination, amount, estimateOnly) {
    check(amount >= dust && account.address !== destination.value, 'Проверь адрес. Минимальная сумма вывода — 546 сатоши.');
    const [utxos, estimates] = await Promise.all([
        request(`/address/${account.address}/utxo`).then(JSON.parse),
        request('/fee-estimates').then(JSON.parse),
    ]);
    const rate = Math.max(1, Number(estimates['3'] ?? estimates['6']));
    check(Number.isFinite(rate), 'Узел Bitcoin не вернул оценку комиссии.');
    const selected = [];
    let available = 0n;
    let change = 0n;
    let funded = false;
    const fees = (inputs, withChange) => BigInt(Math.ceil(rate * (
        12 + inputs * 69 + outputSize(destination.script) + (withChange ? outputSize(account.output) : 0)
    )));
    const eligible = utxos.filter(utxo => utxo.status?.confirmed === true && Number.isSafeInteger(utxo.value) &&
        utxo.value > rate * 69 && /^[a-f0-9]{64}$/.test(utxo.txid) && Number.isInteger(utxo.vout) &&
        utxo.vout >= 0 && utxo.vout <= 0xffffffff).sort((a,b) => b.value - a.value);
    const seen = new Set();
    for (const utxo of eligible) {
        const outpoint = `${utxo.txid}:${utxo.vout}`;
        if (seen.has(outpoint)) continue;
        seen.add(outpoint);
        selected.push(utxo);
        available += BigInt(utxo.value);
        const withChange = available - amount - fees(selected.length, true);
        if (withChange >= dust) {
            change = withChange;
            funded = true;
            break;
        }
        const remainder = available - amount - fees(selected.length, false);
        if (remainder >= 0n && remainder < dust + fees(selected.length, true) - fees(selected.length, false)) {
            funded = true;
            break;
        }
    }
    check(funded, 'Недостаточно подтверждённых BTC с учётом комиссии.');
    check(selected.length * 69 < 99_000, 'Для такой суммы нужно разделить вывод на несколько переводов.');
    if (estimateOnly) return {fee: ((available - amount - change) / 100000000n).toString() + '.' +
        ((available - amount - change) % 100000000n).toString().padStart(8,'0')};
    const psbt = new Psbt({network});
    for (const utxo of selected) {
        psbt.addInput({hash:utxo.txid, index:utxo.vout, witnessUtxo:{script:account.output,value:BigInt(utxo.value)}});
    }
    psbt.addOutput({script:destination.script, value:amount});
    if (change > 0n) psbt.addOutput({script:account.output, value:change});
    psbt.signAllInputs(key);
    psbt.finalizeAllInputs();
    const tx = psbt.extractTransaction();
    const fee = available - amount - change;
    check(fee >= BigInt(Math.ceil(rate * tx.virtualSize())), 'Не удалось рассчитать комиссию Bitcoin.');
    return {raw:tx.toHex(), hash:tx.getId(), expiry:null};
}

export async function bitcoin(job) {
    if (job.action === 'validate') return {address:recipient(job.destination).value};
    check(/^[a-f0-9]{64}$/.test(job.seed), 'Некорректный ключ Bitcoin.');
    const key = signing.fromPrivateKey(Buffer.from(job.seed, 'hex'), {network});
    const account = payments.p2wpkh({pubkey:key.publicKey, network});
    if (job.action === 'account') return {address:account.address};
    if (job.action === 'broadcast') {
        const tx = Transaction.fromHex(job.signed.raw);
        check(tx.getId() === job.signed.hash, 'Подписанный перевод Bitcoin повреждён.');
        await request('/tx', job.signed.raw);
        return {};
    }
    if (job.action === 'status') {
        const id = job.signed.hash;
        check(/^[a-f0-9]{64}$/.test(id), 'Некорректный идентификатор Bitcoin.');
        const data = await request(`/tx/${id}/status`, undefined, true);
        const status = data && JSON.parse(data);
        if (status?.confirmed !== true || !Number.isSafeInteger(status.block_height)) return {state:'pending'};
        const tip = Number(await request('/blocks/tip/height'));
        check(Number.isSafeInteger(tip), 'Узел Bitcoin не вернул высоту блока.');
        return {state:tip - status.block_height >= 2 ? 'sent' : 'pending'};
    }
    check((await request('/block-height/0')).trim() === genesis, 'Подключённый узел Bitcoin не в Mainnet.');
    if (job.action === 'balance' || job.action === 'overview') {
        const {chain_stats, mempool_stats} = JSON.parse(await request(`/address/${account.address}`));
        const totals = [chain_stats.funded_txo_sum, chain_stats.spent_txo_sum, mempool_stats.spent_txo_sum];
        check(totals.every(value => Number.isSafeInteger(value) && value >= 0), 'Некорректный баланс Bitcoin.');
        const [funded, spent, pendingSpent] = totals.map(BigInt);
        check(funded >= spent, 'Некорректный баланс Bitcoin.');
        // Pending inputs may themselves be unconfirmed. Never count their change as available.
        const remaining = funded - spent - pendingSpent;
        const balance = remaining > 0n ? remaining : 0n;
        if (job.action === 'overview') return {address:account.address, balances:{BTC:balance.toString()}};
        return {balance:balance.toString()};
    }
    if (['estimate','prepare'].includes(job.action)) return prepare(key, account, recipient(job.destination), BigInt(job.amount), job.action === 'estimate');
    throw new Error('Неизвестная операция Bitcoin.');
}
