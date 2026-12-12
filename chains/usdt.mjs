import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { Interface, Wallet, getAddress, keccak256, formatUnits } from 'ethers';
// Each worker serves one request. Load only the SDK for its chain.
const job = JSON.parse(readFileSync(0, 'utf8'));
const {TronWeb, utils:tronUtils} = job.network === 'tron' ? await import('tronweb') : {};
const {Keypair, PublicKey, SystemProgram, Transaction, TransactionInstruction} =
    job.network === 'solana' ? await import('@solana/web3.js') : {};
const bs58 = job.network === 'solana' ? (await import('bs58')).default : undefined;

const ETH_TOKEN = '0xdac17f958d2ee523a2206206994597c13d831ec7';
const TRON_TOKEN = 'TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t';
const SOL_TOKEN = PublicKey && new PublicKey('Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB');
const SOL_GENESIS = '5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d';
const TOKEN_PROGRAM_ID = PublicKey && new PublicKey('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA');
const ATA_PROGRAM = PublicKey && new PublicKey('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL');
const evm = new Interface([
    'function balanceOf(address) view returns (uint256)',
    'function transfer(address,uint256)',
    'event Transfer(address indexed from,address indexed to,uint256 value)',
]);
// Contract addresses are pinned per mainnet. Wallet USDT amounts use six decimals.
const evmChains = {
    ethereum: {id:1, coin:'ETH', token:ETH_TOKEN, decimals:6, rpc:process.env.ETHEREUM_RPC_URL || 'https://ethereum-rpc.publicnode.com'},
    bsc: {id:56, coin:'BNB', token:'0x55d398326f99059ff775485246999027b3197955', decimals:18, rpc:process.env.BSC_RPC_URL || 'https://bsc-rpc.publicnode.com'},
    avalanche: {id:43114, coin:'AVAX', token:'0x9702230a8ea53601f5cd2dc00fdbc13d4df4a8c7', decimals:6, rpc:process.env.AVALANCHE_RPC_URL || 'https://avalanche-c-chain-rpc.publicnode.com'},
    celo: {id:42220, coin:'CELO', token:'0x48065fbbe25f71c9282ddf5e1cd6d6a887483d5e', decimals:6, rpc:process.env.CELO_RPC_URL || 'https://forno.celo.org'},
    kaia: {id:8217, coin:'KAIA', token:'0xd077a400968890eacc75cdc901f0356c943e4fdb', decimals:6, rpc:process.env.KAIA_RPC_URL || 'https://public-en.node.kaia.io'},
    kava: {id:2222, coin:'KAVA', token:'0x919c1c267bc06a7039e03fcc2ef738525769109c', decimals:6, rpc:process.env.KAVA_RPC_URL || 'https://kava-evm-rpc.publicnode.com'},
    polygon: {id:137, coin:'POL', token:'0xc2132d05d31c914a87c6611c10748aeb04b58e8f', decimals:6, rpc:process.env.POLYGON_RPC_URL || 'https://polygon-bor-rpc.publicnode.com'},
    berachain: {id:80094, coin:'BERA', token:'0x779ded0c9e1022225f8e0630b35a9b54be713736', decimals:6, rpc:process.env.BERACHAIN_RPC_URL || 'https://rpc.berachain.com'},
    sei: {id:1329, coin:'SEI', token:'0x9151434b16b9763660705744891fa906f660ecc5', decimals:6, rpc:process.env.SEI_RPC_URL || 'https://evm-rpc.sei-apis.com'},
    plasma: {id:9745, coin:'XPL', token:'0xb8ce59fc3717ada4c02eadf9682a9e934f625ebb', decimals:6, rpc:process.env.PLASMA_RPC_URL || 'https://rpc.plasma.to'},
};
const solana = process.env.SOLANA_RPC_URL || 'https://api.mainnet-beta.solana.com';
const tron = (process.env.TRON_RPC_URL || 'https://api.trongrid.io').replace(/\/$/, '');

function check(value, message) {
    if (!value) throw new Error(message);
}

async function post(url, payload, headers = {}) {
    const response = await fetch(url, {
        method: 'POST', headers: { 'Content-Type': 'application/json', ...headers },
        body: JSON.stringify(payload), signal: AbortSignal.timeout(job.action === 'overview' ? 8500 : 4500),
    });
    check(response.ok, `RPC недоступен (HTTP ${response.status}).`);
    return response.json();
}

async function rpc(url, method, params = []) {
    const reply = await post(url, { jsonrpc: '2.0', id: 1, method, params });
    check(!reply.error && Object.hasOwn(reply, 'result'), `Узел отклонил запрос ${method}.`);
    return reply.result;
}

async function tronRpc(method, payload) {
    const headers = process.env.TRON_PRO_API_KEY ? { 'TRON-PRO-API-KEY': process.env.TRON_PRO_API_KEY } : {};
    return post(`${tron}/${method}`, payload, headers);
}

function address(network, value) {
    if (Object.hasOwn(evmChains, network)) {
        check(/^0x[0-9a-fA-F]{40}$/.test(value), 'Нужен адрес EVM в формате 0x.');
        const normalized = getAddress(value);
        check(BigInt(normalized) !== 0n && normalized.toLowerCase() !== evmChains[network].token, 'Укажи адрес кошелька в выбранной сети.');
        return normalized;
    }
    if (network === 'tron') {
        check(/^T[1-9A-HJ-NP-Za-km-z]{33}$/.test(value) && TronWeb.isAddress(value) && value !== TRON_TOKEN,
            'Нужен адрес кошелька TRON, начинающийся с T.');
        return value;
    }
    if (network === 'solana') {
        const key = new PublicKey(value);
        check(key.toBase58() === value && !key.equals(SystemProgram.programId) && PublicKey.isOnCurve(key.toBytes()), 'Нужен адрес кошелька Solana.');
        return value;
    }
    throw new Error('Неизвестная сеть USDT.');
}

function owner(network, seed) {
    check(/^[0-9a-f]{64}$/.test(seed), 'Некорректный ключ кошелька.');
    if (Object.hasOwn(evmChains, network)) return new Wallet(`0x${seed}`).address;
    if (network === 'tron') return TronWeb.address.fromPrivateKey(seed);
    if (network === 'solana') return Keypair.fromSeed(Buffer.from(seed, 'hex')).publicKey.toBase58();
    throw new Error('Неизвестная сеть USDT.');
}

function matchesTransfer(logs, token, from, to, amount) {
    return logs.some(log => {
        if (log.removed === true) return false;
        const address = `0x${log.address.replace(/^0x/i, '').toLowerCase()}`;
        if (address !== token.toLowerCase()) return false;
        try {
            const entry = evm.parseLog({topics: log.topics.map(t => '0x' + t.replace(/^0x/i, '')),
                data: '0x' + log.data.replace(/^0x/i, '')});
            return entry?.name === 'Transfer' && entry.args.from.toLowerCase() === from.toLowerCase()
                && entry.args.to.toLowerCase() === to.toLowerCase() && entry.args.value === amount;
        } catch { return false; }
    });
}

const eth = (network, method, params) => rpc(evmChains[network].rpc, method, params);
const sol = (method, params) => rpc(solana, method, params);
const tronHex = value => '0x' + TronWeb.address.toHex(value).slice(2);
const tronWord = value => TronWeb.address.toHex(value).slice(2).padStart(64, '0');
const solAta = value => PublicKey.findProgramAddressSync(
    [new PublicKey(value).toBuffer(), TOKEN_PROGRAM_ID.toBuffer(), SOL_TOKEN.toBuffer()], ATA_PROGRAM,
)[0];

function solInstructions(payer, destination, receiver, amount) {
    const account = (pubkey, isWritable = false, isSigner = false) => ({pubkey, isSigner, isWritable});
    const createAccount = new TransactionInstruction({
        programId: ATA_PROGRAM, data: Buffer.from([1]),
        keys: [account(payer, true, true), account(receiver, true), account(destination),
            account(SOL_TOKEN), account(SystemProgram.programId), account(TOKEN_PROGRAM_ID)],
    });
    const data = Buffer.alloc(10);
    data[0] = 12; // SPL Token TransferChecked.
    data.writeBigUInt64LE(amount, 1);
    data[9] = 6;
    const transfer = new TransactionInstruction({
        programId: TOKEN_PROGRAM_ID, data,
        keys: [account(solAta(payer), true), account(SOL_TOKEN), account(receiver, true), account(payer, false, true)],
    });
    return [createAccount, transfer];
}

async function verifyNetwork(network) {
    if (Object.hasOwn(evmChains, network)) check(BigInt(await eth(network, 'eth_chainId')) === BigInt(evmChains[network].id), 'RPC подключён к другой сети.');
    if (network === 'tron') check(BigInt(await rpc(tron + '/jsonrpc', 'eth_chainId')) === 728126428n, 'RPC TRON не в Mainnet.');
    if (network === 'solana') check(await sol('getGenesisHash') === SOL_GENESIS, 'RPC Solana не в Mainnet.');
}

async function balance(network, from) {
    if (Object.hasOwn(evmChains, network)) {
        const data = evm.encodeFunctionData('balanceOf', [from]);
        const word = await eth(network, 'eth_call', [{to: evmChains[network].token, data}, 'finalized']);
        check(/^0x[0-9a-f]{64}$/i.test(word), 'Контракт не вернул подтверждённый баланс токена.');
        return BigInt(word);
    }
    if (network === 'tron') {
        const result = await tronRpc('walletsolidity/triggerconstantcontract', {
            owner_address: from, contract_address: TRON_TOKEN, visible: true,
            function_selector: 'balanceOf(address)', parameter: tronWord(from),
        });
        check(result.result?.result && /^[a-f\d]{64}$/i.test(result.constant_result?.[0] || ''), 'Не удалось прочитать баланс TRON.');
        return BigInt('0x' + result.constant_result[0]);
    }
    const result = await sol('getTokenAccountsByOwner', [from, {mint: SOL_TOKEN.toBase58()},
        {encoding:'jsonParsed', commitment:'finalized'}]);
    check(Array.isArray(result.value), 'Не удалось прочитать баланс Solana.');
    const expected = solAta(from).toBase58();
    const entry = result.value.find(row => row.pubkey === expected);
    if (!entry) return 0n;
    const info = entry.account.data?.parsed?.info;
    check(entry.account.owner === TOKEN_PROGRAM_ID.toBase58() && info?.owner === from
        && info?.mint === SOL_TOKEN.toBase58() && info.tokenAmount?.decimals === 6, 'Не удалось проверить токен Solana.');
    return BigInt(info.tokenAmount.amount);
}

async function nativeBalance(network, from, tag = 'finalized') {
    if (Object.hasOwn(evmChains, network)) {
        const value = await eth(network, 'eth_getBalance', [from, tag]);
        check(typeof value === 'string' && /^0x[0-9a-f]+$/i.test(value), 'Узел не вернул баланс монеты.');
        return BigInt(value);
    }
    if (network === 'tron') {
        const account = await tronRpc('walletsolidity/getaccount', {address: from, visible: true});
        check(account && typeof account === 'object' && !account.Error && !account.error,
            'Не удалось прочитать баланс TRX.');
        check(account.balance === undefined || Number.isSafeInteger(account.balance), 'Некорректный баланс TRX.');
        return BigInt(account.balance || 0);
    }
    const {value} = await sol('getBalance', [from, {commitment:'finalized'}]);
    check(Number.isSafeInteger(value) && value >= 0, 'Некорректный баланс SOL.');
    return BigInt(value);
}

function signTron(seed, tx, from, to, amount, data, feeLimit) {
    const raw = tx.raw_data;
    const [contract] = raw.contract || [];
    const params = contract?.parameter?.value;
    const addressHex = address => TronWeb.address.toHex(address).toLowerCase();
    const equalAddress = (value, expected) => {
        try { return addressHex(value) === addressHex(expected); } catch { return false; }
    };
    const valid = data
        ? contract?.type === 'TriggerSmartContract' && equalAddress(params?.contract_address, TRON_TOKEN)
            && params?.data?.toLowerCase() === data && !params.call_value && !params.call_token_value
            && !params.token_id && raw.fee_limit === feeLimit
        : contract?.type === 'TransferContract' && equalAddress(params?.to_address, to)
            && Number.isSafeInteger(params.amount) && BigInt(params.amount) === amount && !raw.fee_limit;
    check(raw.contract?.length === 1 && valid && equalAddress(params?.owner_address, from) && !raw.data
        && raw.expiration > Date.now() && raw.expiration < Date.now() + 15 * 60_000,
        'Узел TRON вернул неожиданные параметры.');
    const normalized = structuredClone(tx);
    normalized.visible = false;
    const value = normalized.raw_data.contract[0].parameter.value;
    value.owner_address = TronWeb.address.toHex(from);
    if (data) value.contract_address = TronWeb.address.toHex(TRON_TOKEN);
    else value.to_address = TronWeb.address.toHex(to);
    const protobuf = tronUtils.transaction.txJsonToPb(normalized);
    const rawBytes = Buffer.from(protobuf.getRawData().serializeBinary());
    const hash = createHash('sha256').update(rawBytes).digest('hex');
    check(hash === tx.txID.toLowerCase() && rawBytes.toString('hex') === tx.raw_data_hex.toLowerCase(),
        'Байты перевода TRON не совпали с проверенными параметрами.');
    const signature = new Wallet(`0x${seed}`).signingKey.sign(`0x${hash}`);
    normalized.signature = [signature.r.slice(2) + signature.s.slice(2) + signature.yParity.toString(16).padStart(2, '0')];
    return {raw: JSON.stringify(normalized), hash, expiry: raw.expiration};
}

async function tronFee(from, to, tx, parameter) {
    const [params, resource, recipient, simulation] = await Promise.all([
        tronRpc('wallet/getchainparameters',{}),
        tronRpc('wallet/getaccountresource',{address:from,visible:true}),
        tronRpc('wallet/getaccount',{address:to,visible:true}),
        parameter ? tronRpc('wallet/triggerconstantcontract',{owner_address:from,contract_address:TRON_TOKEN,
            function_selector:'transfer(address,uint256)',parameter,visible:true}) : null
    ]);
    const rates = Object.fromEntries(params.chainParameter.map(p=>[p.key,p.value ?? 0]));
    const remaining = (limit, used) => Math.max(0,(resource[limit] || 0)-(resource[used] || 0));
    const bytes = tx.raw_data_hex.length/2 + 70 + 64;
    const bandwidth = remaining('NetLimit','NetUsed');
    let fee = 0;
    if (!parameter && !recipient.address) {
        fee = rates.getCreateNewAccountFeeInSystemContract +
            (bandwidth >= bytes*rates.getCreateNewAccountBandwidthRate ? 0 : rates.getCreateAccountFee);
    } else if (Math.max(bandwidth,remaining('freeNetLimit','freeNetUsed')) < bytes) fee = bytes*rates.getTransactionFee;
    if (simulation) {
        check(simulation.result?.result && Number.isSafeInteger(simulation.energy_used),'TRON не вернул оценку энергии.');
        fee += Math.max(0,simulation.energy_used-remaining('EnergyLimit','EnergyUsed'))*rates.getEnergyFee;
    }
    check(Number.isSafeInteger(fee) && fee>=0,'TRON не вернул оценку комиссии.');
    return {fee:formatUnits(BigInt(fee),6)};
}

async function prepare(network, seed, from, to, amount, native, estimateOnly) {
    await verifyNetwork(network);
    check(amount > 0n && from !== to, 'Проверь адрес и сумму.');
    if (!native) check(await balance(network, from) >= amount, 'Недостаточно USDT.');
    if (Object.hasOwn(evmChains, network)) {
        const destination = native ? to : evmChains[network].token;
        const value = native ? amount : 0n;
        const data = native ? '0x' : evm.encodeFunctionData('transfer', [to, amount]);
        const [nonce, price, gas, pendingBalance, confirmedBalance] = await Promise.all([
            eth(network, 'eth_getTransactionCount', [from, 'pending']), eth(network, 'eth_gasPrice'),
            eth(network, 'eth_estimateGas', [{from, to: destination, data, value:'0x' + value.toString(16)}]),
            nativeBalance(network, from, 'pending'), nativeBalance(network, from),
        ]);
        const gasLimit = BigInt(gas) * 120n / 100n;
        const gasPrice = BigInt(price);
        if (estimateOnly) return {fee:formatUnits(BigInt(gas)*gasPrice,18)};
        check(value + gasLimit * gasPrice <= pendingBalance && value + gasLimit * gasPrice <= confirmedBalance, 'Недостаточно '+evmChains[network].coin+' с учётом комиссии.');
        const raw = await new Wallet(`0x${seed}`).signTransaction({
            to: destination, data, value, gasLimit, gasPrice, nonce: Number(BigInt(nonce)), chainId: evmChains[network].id, type: 0,
        });
        return {raw, hash: keccak256(raw), expiry: null};
    }
    if (network === 'tron') {
        check(amount <= BigInt(Number.MAX_SAFE_INTEGER), 'Сумма TRON слишком велика.');
        if (native) {
            check(await nativeBalance(network, from) >= amount, 'Недостаточно TRX.');
            const tx = await tronRpc('wallet/createtransaction', {
                owner_address: from, to_address: to, amount: Number(amount), visible: true,
            });
            check(tx.raw_data, 'Узел TRON не сформировал перевод. Проверь баланс для комиссии.');
            if (estimateOnly) return tronFee(from,to,tx,null);
            return signTron(seed, tx, from, to, amount, null, null);
        }
        const feeLimit = 50_000_000;
        const data = evm.encodeFunctionData('transfer', [tronHex(to), amount]).slice(2).toLowerCase();
        const response = await tronRpc('wallet/triggersmartcontract', {
            owner_address: from, contract_address: TRON_TOKEN, function_selector:'transfer(address,uint256)',
            parameter: data.slice(8), fee_limit: feeLimit, call_value:0, visible:true,
        });
        check(response.result?.result && response.transaction, 'Узел TRON не сформировал перевод. Проверь, что кошелёк активирован и есть TRX для комиссии.');
        if (estimateOnly) return tronFee(from,to,response.transaction,data.slice(8));
        return signTron(seed, response.transaction, from, to, amount, data, feeLimit);
    }

    if (native) check(await nativeBalance(network, from) >= amount, 'Недостаточно подтверждённых SOL.');
    const payer = Keypair.fromSeed(Buffer.from(seed, 'hex'));
    const destination = new PublicKey(to);
    const {value: recent} = await sol('getLatestBlockhash', [{commitment:'confirmed'}]);
    const tx = new Transaction({feePayer: payer.publicKey, blockhash: recent.blockhash,
        lastValidBlockHeight: recent.lastValidBlockHeight});
    if (native) tx.add(SystemProgram.transfer({fromPubkey:payer.publicKey, toPubkey:destination, lamports:amount}));
    else tx.add(...solInstructions(payer.publicKey, destination, solAta(to), amount));
    if (estimateOnly) {
        const [estimate, receiver] = await Promise.all([
            sol('getFeeForMessage',[tx.serializeMessage().toString('base64'),{commitment:'confirmed'}]),
            native ? null : sol('getAccountInfo',[solAta(to).toBase58(),{encoding:'base64'}])
        ]);
        check(Number.isSafeInteger(estimate.value),'Solana не вернула комиссию.');
        const rent = !native && !receiver.value ? await sol('getMinimumBalanceForRentExemption',[165]) : 0;
        return {fee:formatUnits(BigInt(estimate.value)+BigInt(rent),9)};
    }
    tx.sign(payer);
    const raw = tx.serialize().toString('base64');
    const {value} = await sol('simulateTransaction', [raw, {encoding:'base64', sigVerify:true, commitment:'confirmed'}]);
    check(!value.err, 'Solana отклонила проверку перевода. Проверь баланс SOL для комиссии.');
    return {raw, hash: bs58.encode(tx.signature), expiry: recent.lastValidBlockHeight};
}

async function broadcast(network, raw) {
    if (Object.hasOwn(evmChains, network)) await eth(network, 'eth_sendRawTransaction', [raw]);
    if (network === 'tron') {
        const result = await tronRpc('wallet/broadcasttransaction', JSON.parse(raw));
        check(result.result === true || result.code === 'DUP_TRANSACTION_ERROR', 'Узел TRON не подтвердил приём.');
    }
    if (network === 'solana') await sol('sendTransaction', [raw, {encoding:'base64', preflightCommitment:'confirmed'}]);
}

async function status(network, signed, from, to, amount, native) {
    await verifyNetwork(network);
    const {hash, expiry} = signed;
    if (Object.hasOwn(evmChains, network)) {
        const receipt = await eth(network, 'eth_getTransactionReceipt', [hash]);
        if (!receipt) return 'pending';
        const final = await eth(network, 'eth_getBlockByNumber', ['finalized', false]);
        if (!final || BigInt(final.number) < BigInt(receipt.blockNumber)) return 'pending';
        const block = await eth(network, 'eth_getBlockByNumber', [receipt.blockNumber, false]);
        if (!block || !/^0x[0-9a-f]{64}$/i.test(block.hash) || block.hash !== receipt.blockHash
            || receipt.transactionHash !== hash || !block.transactions?.includes(hash)) return 'pending';
        const transferred = native
            ? receipt.from?.toLowerCase() === from.toLowerCase() && receipt.to?.toLowerCase() === to.toLowerCase()
            : matchesTransfer(receipt.logs, evmChains[network].token, from, to, amount);
        return BigInt(receipt.status) === 1n && transferred ? 'sent' : 'failed';
    }
    if (network === 'tron') {
        const receipt = await tronRpc('walletsolidity/gettransactioninfobyid', {value:hash});
        if (receipt.id === hash && receipt.blockNumber) {
            const sent = native
                ? receipt.result !== 'FAILED' && (!receipt.receipt?.result || receipt.receipt.result === 'SUCCESS')
                : receipt.receipt?.result === 'SUCCESS'
                    && matchesTransfer(receipt.log || [], tronHex(TRON_TOKEN), tronHex(from), tronHex(to), amount);
            return sent ? 'sent' : 'failed';
        }
        const final = await tronRpc('walletsolidity/getnowblock', {});
        return final.block_header?.raw_data?.timestamp > expiry + 60_000 ? 'expired' : 'pending';
    }
    const result = await sol('getSignatureStatuses', [[hash], {searchTransactionHistory:true}]);
    const entry = result.value[0];
    if (entry?.confirmationStatus === 'finalized') return entry.err ? 'failed' : 'sent';
    const height = await sol('getBlockHeight', [{commitment:'finalized'}]);
    return !entry && height > expiry ? 'expired' : 'pending';
}

async function main(job) {
    const {network, action, seed, destination, amount, signed, asset = 'USDT'} = job;
    if (network === 'bitcoin') {
        check(asset === 'BTC', 'Эта сеть поддерживает только BTC.');
        const {bitcoin} = await import('./bitcoin.mjs');
        return bitcoin(job);
    }
    const native = asset !== 'USDT';
    check(!native || (evmChains[network]?.coin ?? ({tron:'TRX', solana:'SOL'})[network]) === asset, 'Валюта не поддерживается в этой сети.');
    if (action === 'validate') return {address: address(network, destination)};
    const from = owner(network, seed);
    if (action === 'account') return {address: from};
    const tokenScale = 10n ** BigInt((evmChains[network]?.decimals ?? 6) - 6);
    const scale = native && evmChains[network] ? 1_000_000_000n : tokenScale;
    if (action === 'overview') {
        await verifyNetwork(network);
        const values = await Promise.allSettled([nativeBalance(network, from), balance(network, from)]);
        const balances = {};
        if (values[0].status === 'fulfilled') balances[asset] = (values[0].value / scale).toString();
        if (values[1].status === 'fulfilled') balances.USDT = (values[1].value / tokenScale).toString();
        return {address: from, balances, exactNative: native && evmChains[network] && values[0].status === 'fulfilled' ? formatUnits(values[0].value,18) : null};
    }
    if (action === 'balance') {
        await verifyNetwork(network);
        const value = native ? await nativeBalance(network, from) : await balance(network, from);
        return {balance: (value / scale).toString()};
    }
    if (['estimate','prepare'].includes(action)) return prepare(network, seed, from, address(network, destination), BigInt(amount) * scale, native, action === 'estimate');
    if (action === 'broadcast') {
        await verifyNetwork(network);
        await broadcast(network, signed.raw);
        return {};
    }
    if (action === 'status') return {state: await status(network, signed, from, address(network, destination), BigInt(amount) * scale, native)};
    throw new Error('Неизвестная операция.');
}

try {
    const result = await main(job);
    process.stdout.write(JSON.stringify({result}));
} catch (error) {
    const message = error instanceof Error && /^[А-Яа-яЁё]/.test(error.message) ? error.message : 'Не удалось выполнить запрос сети.';
    process.stdout.write(JSON.stringify({error: message}));
}
