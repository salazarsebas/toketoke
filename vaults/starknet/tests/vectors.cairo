//! The Starknet case of `crates/chains/vectors/vault.json`. Guardians are sorted by address, like
//! the vault wants them.

use toketoke_vault::vault::Signature;

pub const STELLAR: u256 = 0xcee0302d59844d32bdca915c8203dd44b33fbb7edc19051ea37abedf28ecd472;
pub const GATEWAY: u256 = 0x7ea4d08acc8c3cdc7df003a4c8ab94fb647bc00f83c57d4e9f1dd35bdfdba9ad;
pub const NETWORK: u256 = 0x00000000000000000000000000000000000000000000534e5f5345504f4c4941;
pub const VAULT: u256 = 0x0000000000000000000000000000000000000000000000000000000002c0ffee;
pub const COIN: u256 = 0x04718f5a0fc34cc1af16a1cdee98ffb20c31f5cd61d6ab07201858f4287c938d;
pub const DIGEST: u256 = 0x0005914d5a3a25b2a244ab4b65c614ba5cd28ef570f894aa7ab483fd6a04be9f;
pub const ID: u256 = 0xdec431ab966d0a768ed0bd1a4f75f16b07aa7040740af3d1ad27b6a14f71e21c;
pub const RECIPIENT: u256 = 0x0000000000000000000000000000000000000000000000000123456789abcdef;
pub const UNITS: u128 = 12345678;

pub fn operators() -> Array<felt252> {
    array![
        0x07546b1700463c4e178cb7406d0e1ad7e5414d9e, 0x30694650fdd3a286bdfa2f1776adc1b1464a3395,
        0x363fbf7be4ecf600f3ee321047415466cca806f7, 0x484e6b0336b26b4687fca5466738a629282d5d6b,
        0x6e228c497cd4080b72956abd37d55a0c4eacfa35, 0x72e91de13df309a56f2fca62b8f0b5255d40beb3,
        0xe712dcc9cacc1b75e77e0c4aaa3fd70c2163c174,
    ]
}

pub fn operator_keys() -> Array<u256> {
    array![
        0xf1a85580ca823e0d572075a29ed51ec660d916e207940543585e7eb552a7c249,
        0x4284497d56deb1c12ff98c1831f2117eaadbe563f5febe42fc11e3f822f4da53,
        0x226d8be4ed04daa2a09e228678218c1241eae53a13bfa34a2a79d10071d471a2,
        0x54bb4decb95eb3fc779536d40d30929cae28a342a534a3d28199427afb82d053,
        0x02bd3372785de2ce5d0b5fcf2ea56e955485c5c4b34db69679f7fb538806bcc2,
        0x4f7f2803d6595c3ba98ca195649a0129361db644d7a2c5ea8bae7c0fbf960ffb,
        0x237f144da5a123ee55a2dfe17ae7ef71650dd6302de0818a5a9225e79f4e5b83,
    ]
}

pub fn operator_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0xf0f37e8a4d5f5196d1ca0c85fdfee4dc791c558845b9ffc99b86b6966a870bed,
            s: 0x4fb291be34c4d57b58e483745995c41e09f5bb01812bcae3d4f048af5b7facf6,
            v: 27
        },
        Signature {
            r: 0xdb970dc11832f10f5e177d6afeb0d47499917b42ad47f89fbf2b029dad916e47,
            s: 0x51e120bdb65eaf8305a65046bca4359f8fb608d46e5f312bb59a6613493d0ef3,
            v: 28
        },
        Signature {
            r: 0xeeb890021df42e0380b6177978e45f3109ef3e98ad14277a95d3052b8bfe9482,
            s: 0x3e80e415b44bde1cdd83e801742d654bc44511c092535dadcedcac9d428e6df4,
            v: 28
        },
        Signature {
            r: 0x8831e376ff7d3a777bac304bfc8a635f96bf7cbac057c97655295ee3801fc254,
            s: 0x2edcb1d5ad8250c2afc2f3d3717bf1ef0e6768ca060180da0975f7dbdb18de09,
            v: 28
        },
        Signature {
            r: 0xfdca76a0de7aff04ca74bf30be6e45e971a893afc07b28200fe67457f2fd4d15,
            s: 0x48f75b8cac4363f55ac9cbf42ce1cee8b048bdb1bb0c0544d96e99b9fa62a3c4,
            v: 28
        },
        Signature {
            r: 0x6a641d5d59dac1ff882e882ec9baa408e587241b76c3c8022ca7671780604363,
            s: 0x3830ebd763f7708bd5e2c35df2c6fcf1bec8c2e6075a43dca4feed703ff76ca8,
            v: 28
        },
        Signature {
            r: 0xd7e01e5c6e311fce9ca5223a341ea5754cc28a652740aa64d2fe997500bf94b4,
            s: 0x383ab878bcac8646cc6a6b1644c660fa496b769c344caaa6858b40a08121a927,
            v: 28
        },
    ]
}

pub fn cosigners() -> Array<felt252> {
    array![
        0x6f1a7173121a1e0e36b269ce3ff512b9a0e960a0, 0xcf0d75584f3e7dd52f13d5ec9809ae668511ee59,
        0xe74f64382d2056676b225beff5c6584e469d3b69,
    ]
}

pub fn cosigner_keys() -> Array<u256> {
    array![
        0xbe2203bc4a78f6942954e0a96d334817ef28be88b2bb1052a0f7393090fde1c0,
        0x3d63ee3fc32bea249cbeec671acf9098f5dbaaa45c125c1e63f5871f6c1a88a0,
        0x2c4568b050b3608083a5446fe44a483fe211a5844a3ebaf5ea1467a0a60cad18,
    ]
}

pub fn cosigner_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0x9aba907343266f57d0b88932a3ed3ef281cc165206d93cf729090a70761df3e0,
            s: 0x7430af6d0bde8df2bef9194511f11b1e0f706e4cfa8e7c15bd3ebebd6d257702,
            v: 28
        },
        Signature {
            r: 0xd7b6f45aefb685a3d164ecb73989b2be7a659103cfc7a2a052d959d54db84107,
            s: 0x6c0ca8a768e1cd4b6181a8a925e8cbcd8f4282e2ef07b8ee45c78cdd6e17ade2,
            v: 28
        },
        Signature {
            r: 0x9fbd6cd841c475f8c3795c2cce756f654b0b785d833e7edb9a3d1922dbbd5dd3,
            s: 0x022303fa8a4ef0e5de196daedf65635070050a2b3da360d135f6c69a7254c2fc,
            v: 28
        },
    ]
}
