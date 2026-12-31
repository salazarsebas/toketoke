// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.33;

/// Holds Ether for tkETH on Stellar. No owner, no upgrade, no pause: what the constructor gets is final.
/// Amounts are units of the token on Stellar, which has 7 decimals.
contract Vault {
    struct Settings {
        bytes32 stellar;
        bytes32 gateway;
        address[] operators;
        uint256 operatorQuorum;
        address[] cosigners;
        uint256 cosignerQuorum;
        uint256 minimum;
        uint256 maximum;
        uint256 burst;
        uint256 perDay;
    }

    /// What one group of guardians brings to a release. Bit i of `bitmap` names `keys[i]`, and the signatures follow
    /// in ascending bit order.
    struct Group {
        address[] keys;
        uint256 quorum;
        uint256 bitmap;
        bytes signatures;
    }

    struct Bucket {
        uint128 available;
        uint64 at;
    }

    uint256 private constant WEI_PER_UNIT = 1e11;
    /// Half the order of secp256k1. The other half gives a second signature for the same message.
    uint256 private constant HALF_ORDER = 0x7fffffffffffffffffffffffffffffff5d576e7357a4501ddfe92f46681b20a0;

    // The message of `crates/attestation`, as EIP-712.
    bytes32 private constant DOMAIN = keccak256(
        abi.encode(keccak256("EIP712Domain(string name,string version)"), keccak256("toketoke"), keccak256("1"))
    );
    bytes32 private constant SOURCE_TYPE =
        keccak256("SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)");
    bytes32 private constant TRANSFER_TYPE = keccak256(
        "TransferAttestation(uint8 action,SourceEvent source,bytes32 destinationNetwork,bytes32 destinationContract,bytes32 asset,uint256 amount,bytes recipient,uint32 guardianSet,uint64 expiry)SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)"
    );
    bytes32 private constant ASSET_TYPE = keccak256("Asset(bytes32 network,bytes token)");

    bytes32 public immutable stellar;
    bytes32 public immutable gateway;
    /// Hash of both lists and quorums. Reading them from storage would cost more on every release.
    bytes32 public immutable guardiansHash;
    uint256 public immutable minimum;
    uint256 public immutable maximum;
    uint256 public immutable burst;
    uint256 public immutable perDay;
    /// The block of the event with the guardians, so that nobody has to search for it.
    uint256 public immutable madeAt;

    Bucket private bucket;
    mapping(bytes32 id => bool) public paid;
    uint256 public deposits;

    event Guardians(address[] operators, uint256 operatorQuorum, address[] cosigners, uint256 cosignerQuorum);
    event Deposit(uint256 indexed number, bytes32 indexed commit, uint256 units);
    event Released(bytes32 indexed id, address indexed recipient, uint256 units);

    error BadSettings();
    error BelowMinimum();
    error WrongGuardians();
    error WrongQuorum();
    error BadSignature();
    error AlreadyPaid();
    error BadRecipient();
    error OverLimit();
    error PaymentFailed();

    constructor(Settings memory s) {
        checkGroup(s.operators, s.operatorQuorum);
        checkGroup(s.cosigners, s.cosignerQuorum);
        for (uint256 i; i < s.operators.length; ++i) {
            for (uint256 j; j < s.cosigners.length; ++j) {
                if (s.operators[i] == s.cosigners[j]) revert BadSettings();
            }
        }
        // Half of the smallest amount that is split still has to be a deposit.
        if (s.minimum == 0 || s.maximum < 2 * s.minimum || s.burst < s.maximum || s.perDay == 0) revert BadSettings();
        if (s.burst > type(uint64).max || s.perDay > type(uint64).max) revert BadSettings();

        stellar = s.stellar;
        gateway = s.gateway;
        guardiansHash = keccak256(abi.encode(s.operators, s.operatorQuorum, s.cosigners, s.cosignerQuorum));
        minimum = s.minimum;
        maximum = s.maximum;
        burst = s.burst;
        perDay = s.perDay;
        madeAt = block.number;
        bucket = Bucket(uint128(s.burst), uint64(block.timestamp));
        emit Guardians(s.operators, s.operatorQuorum, s.cosigners, s.cosignerQuorum);
    }

    /// Takes everything at the deposit address of `commit`. More than `maximum` becomes several deposits of about the
    /// same size, so that none is left below the minimum. What is below one unit stays here without a record.
    function sweep(bytes32 commit) external {
        uint256 before = address(this).balance;
        bytes memory code = initCode();
        assembly ("memory-safe") {
            // The contract destroys itself at once, which leaves the address free for the next time.
            pop(create2(0, add(code, 32), mload(code), commit))
        }
        uint256 units = (address(this).balance - before) / WEI_PER_UNIT;
        if (units < minimum) revert BelowMinimum();

        uint256 parts = (units - 1) / maximum + 1;
        uint256 number = deposits;
        deposits = number + parts;
        for (uint256 i; i < parts; ++i) {
            emit Deposit(number + i, commit, units / parts + (i < units % parts ? 1 : 0));
        }
    }

    /// Pays a withdrawal that both groups signed. Anybody may bring it.
    function release(bytes32 id, bytes32 recipient, uint256 units, Group calldata operators, Group calldata cosigners)
        external
    {
        bytes32 lists = keccak256(abi.encode(operators.keys, operators.quorum, cosigners.keys, cosigners.quorum));
        if (lists != guardiansHash) revert WrongGuardians();
        if (recipient == 0 || uint256(recipient) >> 160 != 0) revert BadRecipient();
        if (paid[id]) revert AlreadyPaid();

        bytes32 signed = digest(id, recipient, units);
        checkSignatures(signed, operators);
        checkSignatures(signed, cosigners);

        uint256 available = releasable();
        if (units > available) revert OverLimit();
        paid[id] = true;
        bucket = Bucket(uint128(available - units), uint64(block.timestamp));

        address to = address(uint160(uint256(recipient)));
        emit Released(id, to, units);
        (bool ok,) = to.call{value: units * WEI_PER_UNIT}("");
        if (!ok) revert PaymentFailed();
    }

    /// What the bucket holds now. It refills a little every second, like the issuer's on Stellar.
    function releasable() public view returns (uint256) {
        uint256 refilled = bucket.available + perDay * (block.timestamp - bucket.at) / 1 days;
        return refilled < burst ? refilled : burst;
    }

    function depositAddress(bytes32 commit) external view returns (address) {
        bytes32 hash = keccak256(abi.encodePacked(bytes1(0xff), address(this), commit, keccak256(initCode())));
        return address(uint160(uint256(hash)));
    }

    /// PUSH20 of this vault, then SELFDESTRUCT.
    function initCode() private view returns (bytes memory) {
        return abi.encodePacked(bytes1(0x73), address(this), bytes1(0xff));
    }

    function digest(bytes32 id, bytes32 recipient, uint256 units) private view returns (bytes32) {
        bytes32 source = keccak256(abi.encode(SOURCE_TYPE, stellar, gateway, id, 0));
        bytes32 asset = keccak256(abi.encode(ASSET_TYPE, block.chainid, keccak256("")));
        // Action 2 is a release, guardian set 1 the only one, and it never expires.
        bytes memory head = abi.encode(TRANSFER_TYPE, 2, source, block.chainid, address(this));
        bytes memory tail = abi.encode(asset, units, keccak256(abi.encode(recipient)), 1, type(uint64).max);
        return keccak256(abi.encodePacked(hex"1901", DOMAIN, keccak256(bytes.concat(head, tail))));
    }

    /// Strictly ascending from above zero, so no name is zero or there twice.
    function checkGroup(address[] memory keys, uint256 quorum) private pure {
        if (keys.length > 256 || quorum > keys.length || quorum * 2 <= keys.length) revert BadSettings();
        address last;
        for (uint256 i; i < keys.length; ++i) {
            if (keys[i] <= last) revert BadSettings();
            last = keys[i];
        }
    }

    function checkSignatures(bytes32 signed, Group calldata group) private pure {
        if (group.signatures.length != group.quorum * 65 || group.bitmap >> group.keys.length != 0) {
            revert WrongQuorum();
        }
        uint256 used;
        for (uint256 i; i < group.keys.length; ++i) {
            if (group.bitmap >> i & 1 == 0) continue;
            if (used == group.quorum) revert WrongQuorum();
            bytes calldata one = group.signatures[used * 65:(used + 1) * 65];
            ++used;
            bytes32 s = bytes32(one[32:64]);
            // ecrecover answers zero for any v but 27 and 28, and no guardian is zero.
            if (uint256(s) > HALF_ORDER || ecrecover(signed, uint8(one[64]), bytes32(one[:32]), s) != group.keys[i]) {
                revert BadSignature();
            }
        }
        if (used != group.quorum) revert WrongQuorum();
    }
}
