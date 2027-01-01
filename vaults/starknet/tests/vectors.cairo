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

/// A time at which every order is good.
pub const NOW: u64 = 1800000000;
pub const EXPIRY: u64 = 1800518400;
pub const GROUPS_HASH: u256 = 0x1987c49a52cafe6096d2042d55e4c172fee20a8040173aecc3302f4bef6cd8a6;
pub const NEXT_GROUPS_HASH: u256 =
    0x36e627bc2b19cf1cda1df07ae091fef98b5d7045e9e9f2a1139dda8cbfda0097;
pub const SWEEP_DIGEST: u256 = 0x522f14214436e28c310e5fb6d3d8ae390e32cc649e32f421a75ccd05b48b0599;
pub const PROPOSE_DIGEST: u256 = 0xc8a41df5cf1e8e4193f4007300803ce10b7c7fcca630ceee03a79cf68b1902b6;
pub const ACCEPT_DIGEST: u256 = 0x80668f0925ad230df7fbf31439250b8f864ffef9dab0335175559df8433c4f24;
pub const RECOVER_DIGEST: u256 = 0x4667d418ab22be633925134990233888c868e81b09b2331c223120498cb0ee37;

/// Inner commit, address for a refund, and commit of each deposit.
pub fn deposits() -> Array<(u256, u256, u256)> {
    array![
        (
            0xf875d1f05490b0f6176e5634a63da54096fa7dbf1a7dfcccd2890238c40eeed5,
            0x0000000000000000000000000000000000000000000000000123456789abcdef,
            0x66c6fe7fdb665e63559b56c9cd99396dae3d70d06f137d90a47d1b5892a4ee43
        ),
        (
            0xa88283da3559c3688ccd844bb87c919c21560f67522bafa808306ccd7b36e7c2,
            0x0000000000000000000000000000000000000000000000000123456789abcdef,
            0xbd40cb7c40876408ba97c9bc61f42899d305ffe20b9410cb4e17ce72c63c0e57
        ),
    ]
}

pub fn operators() -> Array<felt252> {
    array![
        0x07546b1700463c4e178cb7406d0e1ad7e5414d9e, 0x30694650fdd3a286bdfa2f1776adc1b1464a3395,
        0x363fbf7be4ecf600f3ee321047415466cca806f7, 0x484e6b0336b26b4687fca5466738a629282d5d6b,
        0x6e228c497cd4080b72956abd37d55a0c4eacfa35, 0x72e91de13df309a56f2fca62b8f0b5255d40beb3,
        0xe712dcc9cacc1b75e77e0c4aaa3fd70c2163c174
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
        0x237f144da5a123ee55a2dfe17ae7ef71650dd6302de0818a5a9225e79f4e5b83
    ]
}

pub fn cosigners() -> Array<felt252> {
    array![
        0x6f1a7173121a1e0e36b269ce3ff512b9a0e960a0, 0xcf0d75584f3e7dd52f13d5ec9809ae668511ee59,
        0xe74f64382d2056676b225beff5c6584e469d3b69
    ]
}

pub fn cosigner_keys() -> Array<u256> {
    array![
        0xbe2203bc4a78f6942954e0a96d334817ef28be88b2bb1052a0f7393090fde1c0,
        0x3d63ee3fc32bea249cbeec671acf9098f5dbaaa45c125c1e63f5871f6c1a88a0,
        0x2c4568b050b3608083a5446fe44a483fe211a5844a3ebaf5ea1467a0a60cad18
    ]
}

pub fn recovery() -> Array<felt252> {
    array![
        0x023d8109f37bdb42ad44b7865d647ff4dfef8944, 0x1a5368ef1850c302fb83712091560eed857e0833,
        0x4a7c27a019a678045837ad8d25671e6116f928ae, 0x4dec3d962b4cbf97922795430f4cff06053806d8,
        0xb12786dcea73d964b515ba236bc84a06e3599a5e
    ]
}

pub fn recovery_keys() -> Array<u256> {
    array![
        0x98c3589c12d128075d83e361d7c9754ab62dedf4cf77e60541c761b48aac8618,
        0x2f73faf2914e16a6cb6ab2e5509bb9800ea0bee4c599acf08b3e05a31600dfaa,
        0x6694afcb3821cfe885a5e61cc3cd26029d84fe71644d2907487eb7f09246a047,
        0xdaf2fa8b39d0ea2548e9e1347d8f2f1ee795d4f6ad12ccf88c11355de7395ab8,
        0xbb2a1987c476dd46e11a06ec09d7cfe98d7bebc483f5c206a8d70ea6dba0a0e5
    ]
}

pub fn next_operators() -> Array<felt252> {
    array![
        0x00d6662d284692c183c54b113e543fa9050e868f, 0x305b9397c6a8685509ab201e3844e4202c8f84b2,
        0x4018e405dc286e762aec56dfb058b8559d14923b, 0x470394950c5a40e7865e7c22fc9132d5b7e4823c,
        0xcfa2e8245bf17692fde4a822ebcd5995c4f9e8a5
    ]
}

pub fn next_operator_keys() -> Array<u256> {
    array![
        0x82a7ba1af4f773c0b169324a55a963dcdfba895aafd3d31a57ca152c6b41fabd,
        0x98be1143ea31c0b925511d07a4f52427f81e9f11da6dfabb2ff489cec0b96ab6,
        0x53e3bbef950d37ef2f2f9bbdeb794d772841e7c0e2c0770337f2420965dfc5bb,
        0xea08cf4f525fc9068810b5888fc86a7a57072824207076ee32ae3f836b3a83dc,
        0x8379c282db8db07c3f8977c59d1e3b8f9f91f0c8028697a54021b36068a796b3
    ]
}

pub fn next_cosigners() -> Array<felt252> {
    array![
        0x1e6edcae3d405486a26e726cb0549ca1f7561d94, 0x665203e5a62c38518cd46275b8a360fa5d88dd0b,
        0x89fe7acd93c97f7097fb989c220776d94d274e2d, 0x8e7b599a93a7eb5c80a98902119460504ec6e89f
    ]
}

pub fn next_cosigner_keys() -> Array<u256> {
    array![
        0x524a50965e5cf8cbfb3a56ee2919fbd37a84bf59e45e061baf0c14d8500e9d70,
        0x723eaac02cc4c9487d533ca75139382e84bfff745db8b39691e2175b784b3c19,
        0xcdc68f95203f27320819d119ba644c913853106212c0ad9c3acd50c272025be4,
        0xf217f6a67aa857d0670fa20e5e4e72a84af637d7aeaf08e872ccbc19e00c136c
    ]
}

pub fn next_recovery() -> Array<felt252> {
    array![
        0x6681cb5f44e72d6089b953d02d67bc19bad0f5f4, 0x84f3c9e40cc3fe84b9af6641d4be10cdb80a63eb,
        0xeb031edc1cbf29a7fefb21ddf9fdea9bc56c2238
    ]
}

pub fn next_recovery_keys() -> Array<u256> {
    array![
        0x7c4f1e15f55bcd1204d7dd7d4b053500b1a9b12b435d1f061573055ec258b569,
        0x4db95c9499a39197084b520338da20d9ea29c4564bf19d94157a5d5f076781fc,
        0x4a0dfbc711089d4eb803e844263d3a0ab23ab2a16418c142c2bb051d2c7363e6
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
        }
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
        }
    ]
}

pub fn sweep_operator_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0x799d5bb285ef32451adf30236ad59a0650263e9a9a646740533d9684443b41a0,
            s: 0x0a31de6110a00aae3e19b48e8aafb344a66c6e61fcae1fc3ef3b846e55818163,
            v: 28
        },
        Signature {
            r: 0x9d273cd5597cd466cbfefeec662b0212d746267f488a174e8acce5e4591f431c,
            s: 0x2abe54dac62b97e8b39138e7c9f5a59bcde8600db80b21ff40bdbcb4208250a2,
            v: 28
        },
        Signature {
            r: 0x5c0ac2d9a7e3342312aae8692fb1aad653ff66746a3a14dc1637885409bdd9a9,
            s: 0x23dd54c1081188ef83afe5ecd633dc0c3c8c7a7fd884d404b22a4aec9539e100,
            v: 27
        },
        Signature {
            r: 0x91c3d813b552d9390c9193a96c889ca2ccd50a83a429619bf87d62fe8e0a18f3,
            s: 0x6273f1267d95477e4161dbb3acad9690e6884812fd7d44d104a0bb95c6f56ce2,
            v: 27
        },
        Signature {
            r: 0xf9e1fcea5c0910ae932c3fda39fc1cb2344293d3fb533302d1c48ef25985051e,
            s: 0x3be16adb0749e2dfb1a1f4ae7255badc177f5ba66ad28fb4eaa834ae02b98624,
            v: 27
        }
    ]
}

pub fn sweep_cosigner_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0xa905ce1bf4d2245d9b5b7e4bc51e3d3d2c62b61c2d10fe398256613ba852e4e7,
            s: 0x524c44990b28e4c0bd0a7f1c430b0097a68d4c1bfc54d5d108309cbb12c8623b,
            v: 27
        },
        Signature {
            r: 0x0bc760fdeac63fa25eb2afd398759613e090f7357df0d106cf5fcf0a882a1a1b,
            s: 0x622933d8a578d08137c793b9d11c90fcc5cea54790c793532658addc96250d10,
            v: 27
        }
    ]
}

pub fn propose_operator_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0x786d6f542073526b2831125f9ce0011c3b85a5bc6209cc2aa67128b7d3a750f8,
            s: 0x38b00390e4a7bf9663c12a85d37a1dd3010ef884995bca767a84a7d97ae77420,
            v: 27
        },
        Signature {
            r: 0xdf073e33c8e4a6d1a29bbb3e5b46c365cec43ca3a26020ab7c86db1b0ab7adf7,
            s: 0x18fbe90fc521c782a3025c5599818b59c924e249a198e20db295291086e56366,
            v: 28
        },
        Signature {
            r: 0xdd53f9f76ba48d5a30f9455b150b1f1c9cd5d0c726fa3231847089aad4e62643,
            s: 0x3de3b8828be9c173c3a3d839be2fdfac0c43f92236974a6385f6f53cf783acca,
            v: 28
        },
        Signature {
            r: 0x269202affebec0e67d0219fedce28469b7234c64da3c623245d16e535e496f17,
            s: 0x4220ab6b41e636f6ba5348dcabb461958b3b6bca9a1a6119d764b9d6901e463a,
            v: 27
        },
        Signature {
            r: 0x0cedb1547df71ce5d84c74b2f6fd4cf5d715f21cfb3a709bc084e353f86f7653,
            s: 0x271379733d22f8d043b1f97a84657d610b58488cd37d6c66a13773c5ab120f1a,
            v: 28
        }
    ]
}

pub fn propose_cosigner_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0x11ffe80a7da82eaa1ee09a045f9cee6ff1444c5555edb51b0730f8e7df14385d,
            s: 0x07cda5acfdeb006adbd31a9ff2cf17f0b266415619d9637a955b0ac2eb7b52d6,
            v: 27
        },
        Signature {
            r: 0xcc0a204e736a634d6a538240576a9c1ecf869a7fb8279a22592441239b490626,
            s: 0x415190ff98148f637a7202586aee8e96f1c41fb5f3111214441c6e885a9d3e7f,
            v: 27
        }
    ]
}

pub fn accept_operator_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0x9e1d871b53270a2a0bbefd39d4ac9f276f4dda0782c31ef2ebf0c1b004b576a6,
            s: 0x66627991f7a337f4fc128930b1e166c0726a16964d7a9dd6f756be503b428b96,
            v: 27
        },
        Signature {
            r: 0x3f37bf8a13a01ece4c26c94811d857d28f3e083ab8936c2d072a0435cff70b53,
            s: 0x12e880a8c0540a51732c98799d803e5214da40638313be80ca9eea8aefa5d656,
            v: 27
        },
        Signature {
            r: 0x7aa2349b58f970eab5e0a1897928a977a517d3a15f062b6e2d43e5b0d70aa9f0,
            s: 0x671472fa48f74824205f6022454eb8f2e5ce81ed1ae42c6b38aba5f214142508,
            v: 28
        }
    ]
}

pub fn accept_cosigner_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0x7ae6f8b5aaeb88c544549d638c59a5f2a15631efa84318021e54ed7817ffef14,
            s: 0x4937499ea3f42847cd2469c6f3da499633cb3ebc0eaf8d8a091054ee2a770d59,
            v: 27
        },
        Signature {
            r: 0xa6e6cefe80b46415a38579527889ab6dcd7d198045a144852c56f7deebc5609d,
            s: 0x2022f235cbbc0de6311d732c2d8e0e5004852f482a5d3fe9da810b22c59955fd,
            v: 27
        },
        Signature {
            r: 0x7078a1c10f1b18d98b45bf147e2e864c21709a3626b268bc2ccde59dab9a0a9c,
            s: 0x125b0c626f7ff9e3aea2c85b9935b31a1dc2887d6a20b3f23dc60cdf09a6e4a2,
            v: 28
        }
    ]
}

pub fn recovery_signatures() -> Array<Signature> {
    array![
        Signature {
            r: 0xb6c9dcb242ddd7a1ccce2596b505cb1e979c9cbfec117d56e8481bd079f74e00,
            s: 0x0931167f8828ef1b5c37a231d6f63baf8efe1e03f357437c64dacc30cfba0ab2,
            v: 28
        },
        Signature {
            r: 0x3694c8cbd4dcd3f4c3bef55614dc3043b73b0a0e32dcbf7d3d6be37b8eacfe2e,
            s: 0x7311a4ab554315703b6c9a37e37de822f00eff9c573006ded8354e33b4a71a36,
            v: 28
        },
        Signature {
            r: 0x1c9d2eb99ad18f7b900867da25c300908fbdccbac999ec78b1f91dacdeabefb4,
            s: 0x7b02c8be9a1cad868c96b895879a00afdef337b483de8fad012bf764f5547740,
            v: 28
        }
    ]
}
