# Deployments

[`testnet.json`](testnet.json) comes from the [deployment tool](../tools/deploy/src/deploy.ts), and the server, the website and the guardians read it. This page says the same for people.

## Testnet, since 31 December 2026

The coins on both networks have no value. One party runs every signer, and nobody independent has audited the code.

| On Stellar testnet | Address |
| --- | --- |
| `bridge` | [`CBAO75VU3VNVHWRKRO5XLE7HWSYWV52HSSQ6XJOUV2FSGP3EF35S7BPC`](https://stellar.expert/explorer/testnet/contract/CBAO75VU3VNVHWRKRO5XLE7HWSYWV52HSSQ6XJOUV2FSGP3EF35S7BPC) |
| `bitcoin-client` | [`CBRWLNEZ245ETWSEVC77MHKOCX3J5IKTCHHDUVNFFTDBFL6RUIP56FRE`](https://stellar.expert/explorer/testnet/contract/CBRWLNEZ245ETWSEVC77MHKOCX3J5IKTCHHDUVNFFTDBFL6RUIP56FRE) |
| `guardian-registry` | [`CAXX5DNUAOICOYVQU4ZYSARN5YYXFPKW7PLP5CDNFL6WMT3764QJ54U7`](https://stellar.expert/explorer/testnet/contract/CAXX5DNUAOICOYVQU4ZYSARN5YYXFPKW7PLP5CDNFL6WMT3764QJ54U7) |
| `issuer` | [`CAZO6DSBIDYLJ6F2RBW4XGJ2GXMTU2D7JB45FDFS5CJKM3HZXQ4BPP2Q`](https://stellar.expert/explorer/testnet/contract/CAZO6DSBIDYLJ6F2RBW4XGJ2GXMTU2D7JB45FDFS5CJKM3HZXQ4BPP2Q) |
| tkBTC, the asset | [`tkBTC:GCMQKLOOWIWBT77B4UF6DLUUWCGZUHXOKQVG3XREQLE6ACKF7BO7YLW2`](https://stellar.expert/explorer/testnet/asset/tkBTC-GCMQKLOOWIWBT77B4UF6DLUUWCGZUHXOKQVG3XREQLE6ACKF7BO7YLW2) |
| tkBTC, as a contract | [`CCGACP3G74DST4IESZHT2442YW5KXZEHZSCR3LLWNQ3INDR6LSAWS3UI`](https://stellar.expert/explorer/testnet/contract/CCGACP3G74DST4IESZHT2442YW5KXZEHZSCR3LLWNQ3INDR6LSAWS3UI) |

| On Bitcoin signet | Address |
| --- | --- |
| The vault: five of seven operators and two of three co-signers | [`tb1q35463t2zzjym7tkysj8v7ys82khnw7yt9s2thla6ke0wkjlf2k5qvgau3c`](https://mempool.space/signet/address/tb1q35463t2zzjym7tkysj8v7ys82khnw7yt9s2thla6ke0wkjlf2k5qvgau3c) |

Every deposit has an address of its own. The money waits there until it pays a withdrawal or is moved into the vault.

| Asset | From | To | Per transfer | In total | Fee |
| --- | --- | --- | --- | --- | --- |
| Bitcoin, as tkBTC with 7 decimals | Bitcoin signet | Stellar testnet | 0.00005 to 3 BTC | 25 BTC a day, 100 BTC in all | 0.1 percent, at least 500 satoshis |
| tkBTC | Stellar testnet | Bitcoin signet | 0.000055 to 3 BTC | 3 BTC in about three hours | 0.1 percent, at least 500 satoshis |

## Check it yourself

The code on chain is the code in this repository:

```sh
stellar contract fetch --network testnet --id CBAO75VU3VNVHWRKRO5XLE7HWSYWV52HSSQ6XJOUV2FSGP3EF35S7BPC --out-file bridge.wasm
shasum -a 256 bridge.wasm         # the hash of bridge.wasm in contracts/hashes.txt
ci/build-contracts.sh --check     # builds the source again and compares, needs Docker
```

Nobody can issue tkBTC by hand: on the page of the asset, the account that issues it has no signer with any weight, and the administrator of the token is `issuer`.

What the vault holds is on its page above and on those of the deposits, and what exists as tkBTC is on the page of the asset. [`count-reserve.ts`](../examples/count-reserve.ts) counts both, coin by coin, without believing a server.

## Earlier deployments

Contracts cannot be upgraded, so a correction gets new addresses. Do not use the old ones.

| Bridge | Lived | Replaced because |
| --- | --- | --- |
| `CDSCOTGXMMA2ZPH7NAHWMS73LJEEREI4JB5RP4M2I27ZWQXBD4RS6ZNT` | A few hours of 31 December 2026, and never held a coin | After a reorganization it could take a depositor who left alone for a thief ([#11](https://github.com/salazarsebas/toketoke/pull/11)) |
