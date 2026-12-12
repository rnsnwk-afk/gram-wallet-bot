import { readFileSync } from 'node:fs';
import { Address } from '@ton/core';
import { Omniston, WebSocketTransport, isSwapQuote } from '@ston-fi/omniston-sdk';

const OMNISTON = 'wss://omni-ws.ston.fi';
const USDT = 'EQCxE6mUtQJKFnGfaROTKOt1lZbDiiX1kCixRv7Nw2Id_sDs';
const fee = JSON.parse(readFileSync(new URL("./swap-fee.json", import.meta.url), "utf8"));

function asset(symbol) {
    if (symbol === 'GRAM') return {chain:{ $case:'ton', value:{kind:{$case:'native',value:{}}} }};
    if (symbol === 'USDT') return {chain:{ $case:'ton', value:{kind:{$case:'jetton',value:USDT}} }};
    throw new Error('Доступна пара GRAM ↔ USDT в TON.');
}

function feeAddress(input) {
    if (typeof input !== 'string' || !input.trim()) throw new Error('Укажи публичный адрес для комиссии.');
    const parsed = /^-?\d+:[0-9a-f]{64}$/i.test(input.trim())
        ? {address: Address.parseRaw(input.trim()), isTestOnly: false}
        : Address.parseFriendly(input.trim());
    if (parsed.isTestOnly || parsed.address.workChain !== 0) throw new Error('Нужен адрес TON Mainnet.');
    return parsed.address;
}

function validAsset(received, expected) {
    const kind = received?.chain?.value?.kind;
    const target = expected.chain.value.kind;
    if (received?.chain?.$case !== 'ton' || kind?.$case !== target.$case) return false;
    return target.$case === 'native' || Address.parse(kind.value).equals(Address.parse(target.value));
}

async function requestQuote({from, to, amount}) {
    if (from === to || typeof amount !== 'string' || !/^[1-9]\d*$/.test(amount)) throw new Error('Проверь валюты и сумму.');
    const integrator = feeAddress(process.env.SWAP_FEE_ADDRESS || fee.address);
    const inputAsset = asset(from);
    const outputAsset = asset(to);
    const request = {
        inputAsset, outputAsset, amount: {$case:'inputUnits',value:amount},
        integratorAddress: {chain:{$case:'ton',value:integrator.toString()}},
        integratorFeePips: fee.feePips,
        settlementParams: [{params:{$case:'swap',value:{flexibleIntegratorFee:false,maxPriceSlippagePips:10_000}}}],
    };

    const transport = new WebSocketTransport(OMNISTON);
    const client = new Omniston({apiUrl:OMNISTON, transport});
    let subscription;
    let timer;
    try {
        return await new Promise((resolve, reject) => {
            timer = setTimeout(() => reject(new Error('Omniston не вернул котировку вовремя.')), 8_000);
            subscription = client.requestForQuote(request).subscribe({
                next(event) {
                    if (event.$case !== 'quoteUpdated') return;
                    const quote = event.value;
                    try {
                        if (!isSwapQuote(quote) || quote.inputUnits !== amount ||
                            !validAsset(quote.inputAsset, inputAsset) || !validAsset(quote.outputAsset, outputAsset) ||
                            quote.integratorAddress?.chain?.$case !== 'ton' ||
                            !Address.parse(quote.integratorAddress.chain.value).equals(integrator)) return;
                        if (!/^\d+$/.test(quote.integratorFeeUnits) || !/^[1-9]\d*$/.test(quote.outputUnits)) return;
                        resolve({id:quote.quoteId, from, to, input:amount, output:quote.outputUnits,
                            minimum:quote.settlementData.value.minOutputAmount, feePips:fee.feePips,
                            integratorFee:quote.integratorFeeUnits, protocolFee:quote.protocolFeeUnits,
                            networkBudget:quote.gasBudget, quotedAt:quote.quoteTimestamp});
                    } catch (error) { reject(error); }
                },
                error: reject,
            });
        });
    } finally {
        clearTimeout(timer);
        subscription?.unsubscribe();
        transport.close();
    }
}

try {
    const result = await requestQuote(JSON.parse(readFileSync(0, 'utf8')));
    process.stdout.write(JSON.stringify({result}));
} catch (error) {
    const message = error instanceof Error && /^[А-Яа-яЁё]/.test(error.message) ? error.message : 'Не удалось получить котировку Omniston.';
    process.stdout.write(JSON.stringify({error:message}));
    process.exitCode = 1;
}
