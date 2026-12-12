import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { Interface, Transaction as EthereumTransaction } from 'ethers';
import { TronWeb, utils as tronUtils } from 'tronweb';
import { Keypair, PublicKey, SystemInstruction, Transaction as SolanaTransaction } from '@solana/web3.js';
import { networks, payments, Transaction as BitcoinTransaction } from 'bitcoinjs-lib';
import { Wallet } from 'ethers';

const seed = '42'.repeat(32);
const evm = new Interface(['function transfer(address,uint256)']);
const events = new Interface(['event Transfer(address indexed from,address indexed to,uint256 value)']);
const trustedContract = '0xdac17f958d2ee523a2206206994597c13d831ec7';
const expectedHash = '0x'+'12'.repeat(32);
const expectedBlock = '0x'+'34'.repeat(32);
let receipt;
let fundedBitcoin = 3000;
const token = 'TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t';
const rpcResults = {
    eth_chainId: '0x1', eth_call: '0x'+'1e8480'.padStart(64,'0'), getBalance:{value:100000000}, eth_getTransactionCount: '0x7',
    eth_gasPrice: '0x3b9aca00', eth_estimateGas: '0xc350', eth_getBalance: '0x8ac7230489e80000',
    getGenesisHash: '5eykt4UsFv8P8NJdTREpY1vzqKqZKvdpKuc147dw2N9d',
    getLatestBlockhash: {value: {blockhash: Keypair.fromSeed(Buffer.alloc(32, 7)).publicKey.toBase58(), lastValidBlockHeight: 100}},
    getFeeForMessage: {value:5000}, getAccountInfo: {value:null}, getMinimumBalanceForRentExemption:2039280,
    simulateTransaction: {value: {err: null}},
};

function tronFixture(request, native = false) {
    const timestamp = Date.now();
    const raw_data = {
        ref_block_bytes: 'abcd', ref_block_hash: '0102030405060708', timestamp, expiration: timestamp + 60_000,
        fee_limit: request.fee_limit,
        contract: [{type: native ? 'TransferContract' : 'TriggerSmartContract', parameter: {
            type_url: native ? 'type.googleapis.com/protocol.TransferContract' : 'type.googleapis.com/protocol.TriggerSmartContract',
            value: native ? {owner_address: request.owner_address, to_address: request.to_address, amount: request.amount}
                : {owner_address: request.owner_address, contract_address: request.contract_address, data: 'a9059cbb' + request.parameter},
        }}],
    };
    const normalized = structuredClone(raw_data);
    const value = normalized.contract[0].parameter.value;
    value.owner_address = TronWeb.address.toHex(value.owner_address);
    if (native) value.to_address = TronWeb.address.toHex(value.to_address);
    else value.contract_address = TronWeb.address.toHex(value.contract_address);
    const protobuf = tronUtils.transaction.txJsonToPb({raw_data: normalized, visible: false});
    const bytes = Buffer.from(protobuf.getRawData().serializeBinary());
    const transaction = {visible:true, raw_data, raw_data_hex:bytes.toString('hex'), txID: createHash('sha256').update(bytes).digest('hex')};
    return native ? transaction : {result: {result: true}, transaction};
}

const server = createServer(async (req, res) => {
    let body = '';
    for await (const chunk of req) body += chunk;
    if (req.url === '/block-height/0') {
        res.end('000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f');
        return;
    }
    const request = body ? JSON.parse(body) : {};
    let reply;
    if (request.method === 'eth_call') assert.equal(request.params[1],'finalized');
    if (['getBalance','getTokenAccountsByOwner'].includes(request.method)) assert.equal(request.params.at(-1).commitment,'finalized');
    if (/^\/address\/[^/]+$/.test(req.url)) {
        reply = {chain_stats:{funded_txo_sum:fundedBitcoin,spent_txo_sum:500},
            mempool_stats:{funded_txo_sum:900000000,spent_txo_sum:300}};
    } else if (req.url.startsWith('/evm/')) {
        const [, , id, precision] = req.url.split('/');
        if (request.method === 'eth_chainId') reply = {result:'0x'+Number(id).toString(16)};
        else if (request.method === 'eth_call') reply = {result:'0x'+(2n*10n**BigInt(precision)).toString(16).padStart(64,'0')};
        else reply = {result:rpcResults[request.method]};
    }
    else if (req.url === '/jsonrpc') reply = {result: '0x2b6653dc'};
    else if (['/walletsolidity/getaccount','/wallet/getaccount'].includes(req.url)) reply = {balance: 100_000_000,address:request.address};
    else if (req.url === '/wallet/getaccountresource') reply = {freeNetLimit:1000};
    else if (req.url === '/wallet/getchainparameters') reply = {chainParameter:[{key:'getEnergyFee',value:100},{key:'getTransactionFee',value:1000}]};
    else if (['/walletsolidity/triggerconstantcontract','/wallet/triggerconstantcontract'].includes(req.url)) reply = {result: {result: true}, energy_used:10000, constant_result: ['1e8480'.padStart(64, '0')]};
    else if (req.url === '/wallet/triggersmartcontract') reply = tronFixture(request);
    else if (req.url === '/wallet/createtransaction') reply = tronFixture(request, true);
    else if (req.url === '/fee-estimates') reply = {'3': 3};
    else if (req.url?.endsWith('/utxo')) reply = [{value:2_000_000, txid:'a'.repeat(64), vout:0, status:{confirmed:true}}];
    else if (request.method === 'getTokenAccountsByOwner') {
        const owner = Keypair.fromSeed(Buffer.from(seed, 'hex')).publicKey;
        const mint = new PublicKey('Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB');
        const tokenProgram = new PublicKey('TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA');
        const ataProgram = new PublicKey('ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL');
        const [ata] = PublicKey.findProgramAddressSync([owner.toBuffer(), tokenProgram.toBuffer(), mint.toBuffer()], ataProgram);
        reply = {result: {value: [{pubkey: ata.toBase58(), account: {
            owner: tokenProgram.toBase58(), data: {parsed: {info: {
                owner: owner.toBase58(), mint: mint.toBase58(), tokenAmount: {decimals: 6, amount: '2000000'},
            }}},
        }}]}};
    }
    else if (request.method === 'eth_getTransactionReceipt') reply = {result:receipt};
    else if (request.method === 'eth_getBlockByNumber') reply = {result:{
        number:'0x10',hash:expectedBlock,transactions:[expectedHash]
    }};
    else if (Object.hasOwn(rpcResults, request.method)) reply = {result: rpcResults[request.method]};
    else reply = {error: {message:'Unexpected test request'}};
    res.setHeader('content-type','application/json');
    res.end(JSON.stringify(reply));
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const url = `http://127.0.0.1:${server.address().port}`;

const newChains = [
    ['bsc',56,'BNB',18,'0x55d398326f99059ff775485246999027b3197955'],
    ['avalanche',43114,'AVAX',6,'0x9702230a8ea53601f5cd2dc00fdbc13d4df4a8c7'],
    ['celo',42220,'CELO',6,'0x48065fbbe25f71c9282ddf5e1cd6d6a887483d5e'],
    ['kaia',8217,'KAIA',6,'0xd077a400968890eacc75cdc901f0356c943e4fdb'],
    ['kava',2222,'KAVA',6,'0x919c1c267bc06a7039e03fcc2ef738525769109c'],
    ['polygon',137,'POL',6,'0xc2132d05d31c914a87c6611c10748aeb04b58e8f'],
    ['berachain',80094,'BERA',6,'0x779ded0c9e1022225f8e0630b35a9b54be713736'],
    ['sei',1329,'SEI',6,'0x9151434b16b9763660705744891fa906f660ecc5'],
    ['plasma',9745,'XPL',6,'0xb8ce59fc3717ada4c02eadf9682a9e934f625ebb'],
];
const evmUrls = Object.fromEntries(newChains.map(([network,id,,precision]) => [
    network.toUpperCase()+'_RPC_URL', url+'/evm/'+id+'/'+precision
]));

async function prepare(network, destination, asset = "USDT", action = "prepare") {
    const child = spawn(process.execPath, ['usdt.mjs'], {
        env:{...process.env, ...evmUrls, ETHEREUM_RPC_URL:url, TRON_RPC_URL:url, SOLANA_RPC_URL:url, BITCOIN_API_URL:url},
        stdio:['pipe','pipe','inherit'],
    });
    child.stdin.end(JSON.stringify({network, action, seed, destination, amount:'1250000', asset, signed:{hash:expectedHash}}));
    let output = '';
    for await (const chunk of child.stdout) output += chunk;
    const response = JSON.parse(output);
    assert.ok(response.result, `${network}: ${response.error}`);
    return response.result;
}

try {
    assert.equal((await prepare('bitcoin', null, 'BTC', 'balance')).balance,'2200');
    fundedBitcoin = 500;
    assert.equal((await prepare('bitcoin', null, 'BTC', 'balance')).balance,'0');
    const ethDest = '0x000000000000000000000000000000000000002a';
    const encoded = events.encodeEventLog('Transfer',[new Wallet('0x'+seed).address,ethDest,1_250_000n]);
    const log = {address:trustedContract, ...encoded};
    receipt = {transactionHash:expectedHash,blockHash:expectedBlock,blockNumber:'0x10',status:'0x1',logs:[log]};
    const checkStatus = async expected => assert.equal((await prepare('ethereum',ethDest,'USDT','status')).state,expected);
    await checkStatus('sent');
    receipt.logs = [{...log,address:ethDest}];
    await checkStatus('failed');
    receipt.logs = [{...log,removed:true}];
    await checkStatus('failed');
    receipt.logs = [log];
    receipt.blockHash = '0x'+'00'.repeat(32);
    await checkStatus('pending');
    receipt.blockHash = expectedBlock;
    receipt.blockNumber = '0x11';
    await checkStatus('pending');
    const eth = await prepare('ethereum', ethDest);
    const ethTx = EthereumTransaction.from(eth.raw);
    assert.equal(ethTx.chainId, 1n);
    assert.equal(ethTx.hash, eth.hash);
    assert.equal(ethTx.to.toLowerCase(), '0xdac17f958d2ee523a2206206994597c13d831ec7');
    assert.equal(ethTx.data, evm.encodeFunctionData('transfer', [ethDest, 1_250_000]));
    for (const [network,id,coin,precision,contract] of newChains) {
        const tx = EthereumTransaction.from((await prepare(network, ethDest)).raw);
        assert.equal(tx.chainId,BigInt(id));
        assert.equal(tx.to.toLowerCase(),contract);
        assert.equal(tx.data,evm.encodeFunctionData('transfer',[ethDest,1_250_000n * 10n**BigInt(precision-6)]));
        const native = EthereumTransaction.from((await prepare(network, ethDest, coin)).raw);
        assert.equal(native.chainId,BigInt(id));
        assert.equal(native.value,1_250_000_000_000_000n);
        const overview = await prepare(network, ethDest, coin, 'overview');
        assert.equal(overview.balances.USDT,'2000000');
        assert.equal(overview.exactNative,'10.0');
    }
    const tronDest = TronWeb.address.fromPrivateKey('43'.repeat(32));
    const tron = await prepare('tron', tronDest);
    const tronTx = JSON.parse(tron.raw);
    assert.equal(tronTx.txID, tron.hash);
    assert.equal(tronTx.signature[0].length, 130);
    assert.equal(tronTx.raw_data.contract[0].parameter.value.data, evm.encodeFunctionData(
        'transfer', ['0x' + TronWeb.address.toHex(tronDest).slice(2), 1_250_000],
    ).slice(2));
    const solDest = Keypair.fromSeed(Buffer.alloc(32, 43)).publicKey.toBase58();
    const sol = await prepare('solana', solDest);
    const solTx = SolanaTransaction.from(Buffer.from(sol.raw,'base64'));
    assert.ok(solTx.verifySignatures());
    assert.equal(solTx.instructions[0].keys[2].pubkey.toBase58(), solDest);
    assert.equal(solTx.instructions[1].data.readBigUInt64LE(1), 1_250_000n);
    assert.equal(sol.expiry,100);
    const ethNative = EthereumTransaction.from((await prepare('ethereum', ethDest, 'ETH')).raw);
    assert.equal(ethNative.value, 1_250_000n * 1_000_000_000n);
    assert.equal(ethNative.to.toLowerCase(), ethDest);
    const tronNative = JSON.parse((await prepare('tron', tronDest, 'TRX')).raw);
    assert.equal(tronNative.raw_data.contract[0].type, 'TransferContract');
    assert.equal(tronNative.raw_data.contract[0].parameter.value.amount, 1_250_000);
    const solNative = SolanaTransaction.from(Buffer.from((await prepare('solana', solDest, 'SOL')).raw, 'base64'));
    assert.equal(SystemInstruction.decodeTransfer(solNative.instructions[0]).lamports, 1_250_000n);
    assert.ok(solNative.verifySignatures());

    const btcPubkey = new Wallet('0x' + '43'.repeat(32)).signingKey.compressedPublicKey.slice(2);
    const btcDest = payments.p2wpkh({pubkey:Buffer.from(btcPubkey,'hex'),network:networks.bitcoin});
    const bitcoin = await prepare('bitcoin', btcDest.address, 'BTC');
    const btcTx = BitcoinTransaction.fromHex(bitcoin.raw);
    assert.equal(btcTx.getId(), bitcoin.hash);
    assert.equal(btcTx.outs[0].value, 1_250_000n);
    assert.equal(Buffer.from(btcTx.outs[0].script).toString('hex'), Buffer.from(btcDest.output).toString('hex'));
    assert.equal(btcTx.ins[0].witness.length, 2);
    for (const [network,to,asset,fee] of [
        ['ethereum',ethDest,'ETH','0.00005'], ['ethereum',ethDest,'USDT','0.00005'],
        ['tron',tronDest,'TRX','0.0'], ['tron',tronDest,'USDT','1.0'],
        ['solana',solDest,'SOL','0.000005'], ['solana',solDest,'USDT','0.00204428'],
        ['bitcoin',btcDest.address,'BTC','0.00000429'],
    ]) {
        assert.deepEqual(await prepare(network,to,asset,'estimate'),{fee});
    }
    console.log('Verified local signing and amount encoding for BTC, TRX, SOL and '+(newChains.length+1)+' EVM networks.');
} finally {
    server.close();
}
