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

| On Stellar testnet, for Starknet | Address |
| --- | --- |
| `gateway` | [`CDEVKWF6ABW5TXOQWV5WD3C6JWEWSTTVGHOWQ7MFRBZAWCMA5KTCASO2`](https://stellar.expert/explorer/testnet/contract/CDEVKWF6ABW5TXOQWV5WD3C6JWEWSTTVGHOWQ7MFRBZAWCMA5KTCASO2) |
| `guardian-registry` of the co-signers. The operators are in the one above | [`CDKHWXMASJZ3IUJNQZLK2Q7UDKPWTAFHYHCY67DJSZTZE7WMSM5T3ODF`](https://stellar.expert/explorer/testnet/contract/CDKHWXMASJZ3IUJNQZLK2Q7UDKPWTAFHYHCY67DJSZTZE7WMSM5T3ODF) |
| `issuer` | [`CDO6QTY3JTFOHQXSIB6LERAXNAYJVPKSMOGIYUTL45PXENO2X4BLCPWX`](https://stellar.expert/explorer/testnet/contract/CDO6QTY3JTFOHQXSIB6LERAXNAYJVPKSMOGIYUTL45PXENO2X4BLCPWX) |
| tkSTRK, the asset | [`tkSTRK:GBJ3IJKZR4NE6NLIJAHSCYFKKX33Z7M2CHTI3YBWDH6ICCTNRR7G6MPZ`](https://stellar.expert/explorer/testnet/asset/tkSTRK-GBJ3IJKZR4NE6NLIJAHSCYFKKX33Z7M2CHTI3YBWDH6ICCTNRR7G6MPZ) |
| tkSTRK, as a contract | [`CBE7V4RRP4NMX4L3S2DNQWX6CIKSINOVGPW7TOF6UBEGVU7BX24NHHPP`](https://stellar.expert/explorer/testnet/contract/CBE7V4RRP4NMX4L3S2DNQWX6CIKSINOVGPW7TOF6UBEGVU7BX24NHHPP) |

| On Bitcoin signet | Address |
| --- | --- |
| The vault: five of seven operators and two of three co-signers | [`tb1q35463t2zzjym7tkysj8v7ys82khnw7yt9s2thla6ke0wkjlf2k5qvgau3c`](https://mempool.space/signet/address/tb1q35463t2zzjym7tkysj8v7ys82khnw7yt9s2thla6ke0wkjlf2k5qvgau3c) |

| On Starknet Sepolia | Address |
| --- | --- |
| The vault: five of seven operators and two of three co-signers | [`0x037fcafae5d752fd43074ca3a443408d5d86ebfc085c5bc5728780b6792ac5a8`](https://sepolia.voyager.online/contract/0x037fcafae5d752fd43074ca3a443408d5d86ebfc085c5bc5728780b6792ac5a8) |

Every deposit has an address of its own. Bitcoin waits there until it pays a withdrawal or is moved into the vault, and STRK is moved into the vault right away.

Ethereum and Solana have no vault on a public test network yet.

| Asset | From | To | Per transfer | In total | Fee |
| --- | --- | --- | --- | --- | --- |
| Bitcoin, as tkBTC with 7 decimals | Bitcoin signet | Stellar testnet | 0.00005 to 3 BTC | 25 BTC a day, 100 BTC in all | 0.1 percent, at least 500 satoshis |
| tkBTC | Stellar testnet | Bitcoin signet | 0.000055 to 3 BTC | 3 BTC in about three hours | 0.1 percent, at least 500 satoshis |
| STRK, as tkSTRK with 7 decimals | Starknet Sepolia | Stellar testnet | 10 to 25,000 STRK | 100,000 STRK at once, 1,000,000 a day, 10,000,000 in all | 0.1 percent, at least 0.5 STRK |
| tkSTRK | Stellar testnet | Starknet Sepolia | 10 to 25,000 STRK | 100,000 STRK at once, 1,000,000 a day | 0.1 percent, at least 0.5 STRK |

## The first transfers

On 31 December 2026 we sent 20 STRK to Stellar and back, three times. It took 27 to 30 seconds there and 19 or 20 seconds back, from the payment to the finished transfer. These are the transactions of the first trip:

| Step | Transaction |
| --- | --- |
| 20 STRK paid to the deposit address | [`0x213486c36444e299ddb9d0a1c6776962642cc1881f1bae754b053909709802a`](https://sepolia.voyager.online/tx/0x213486c36444e299ddb9d0a1c6776962642cc1881f1bae754b053909709802a) |
| The vault takes them | [`0x042a023aca1186bb382dc191b870b45c9fcbf3d72d6efe9c091ee6ba720cfcd9`](https://sepolia.voyager.online/tx/0x042a023aca1186bb382dc191b870b45c9fcbf3d72d6efe9c091ee6ba720cfcd9) |
| 19.5 tkSTRK issued | [`9358febff15615e57e7ff3e75034fa7b9fe7ea901ed1b3f354c863d2ddb1a969`](https://stellar.expert/explorer/testnet/tx/9358febff15615e57e7ff3e75034fa7b9fe7ea901ed1b3f354c863d2ddb1a969) |
| 19.5 tkSTRK burned | [`2dd302df8a94328653959f09171a24a13657d3a5b9e73d60ff9ad3be3070a072`](https://stellar.expert/explorer/testnet/tx/2dd302df8a94328653959f09171a24a13657d3a5b9e73d60ff9ad3be3070a072) |
| The vault pays 19 STRK | [`0x02c6143a9216d7f98cffdfa75675624ea7072c57834ee7a82783c005eecb7137`](https://sepolia.voyager.online/tx/0x02c6143a9216d7f98cffdfa75675624ea7072c57834ee7a82783c005eecb7137) |

Nobody has moved signet coins through the Bitcoin route yet.

## Check it yourself

The code on chain is the code in this repository:

```sh
stellar contract fetch --network testnet --id CBAO75VU3VNVHWRKRO5XLE7HWSYWV52HSSQ6XJOUV2FSGP3EF35S7BPC --out-file bridge.wasm
shasum -a 256 bridge.wasm         # the hash of bridge.wasm in contracts/hashes.txt
ci/build-contracts.sh --check     # builds the source again and compares, needs Docker
```

For Starknet, ask any node which class the vault has. It is `0x050d940bfcadf14bd0031397ec342ff5134604c53a9979ece4f0d01f0759f983`, the hash of [`Vault.sierra.json`](../vaults/starknet/artifacts/Vault.sierra.json), and `vaults/starknet/test.sh` checks that this file is what the source builds:

```sh
curl -s https://starknet-sepolia-rpc.publicnode.com -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,
  "method":"starknet_getClassHashAt","params":["latest","0x037fcafae5d752fd43074ca3a443408d5d86ebfc085c5bc5728780b6792ac5a8"]}'
```

Nobody can issue tkBTC or tkSTRK by hand: on the page of the asset, the account that issues it has no signer with any weight, and the administrator of the token is its `issuer`.

What a vault holds is on its page above, for Bitcoin also on those of the deposits, and what exists as a token is on the page of the asset. [`count-reserve.ts`](../examples/count-reserve.ts) counts both without believing a server.

## Earlier deployments

Contracts cannot be upgraded, so a correction gets new addresses. Do not use the old ones.

| Bridge | Lived | Replaced because |
| --- | --- | --- |
| `CDSCOTGXMMA2ZPH7NAHWMS73LJEEREI4JB5RP4M2I27ZWQXBD4RS6ZNT` | A few hours of 31 December 2026, and never held a coin | After a reorganization it could take a depositor who left alone for a thief ([#11](https://github.com/salazarsebas/toketoke/pull/11)) |
