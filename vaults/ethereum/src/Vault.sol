// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.33;

/// Holds Ether for tkETH on Stellar. No owner, no upgrade, no pause: what the constructor gets is final, but for the
/// guardians, who can name others. Amounts are units of the token on Stellar, which has 7 decimals.
contract Vault {
    struct Settings {
        bytes32 stellar;
        bytes32 gateway;
        /// The first guardians, encoded as in `propose`.
        bytes groups;
        uint256 minimum;
        uint256 maximum;
        uint256 burst;
        uint256 perDay;
        /// Seconds without a sign of the guardians, after which the recovery holders may name new ones.
        uint256 quiet;
        /// Seconds that everybody has to see what they named before it counts.
        uint256 delay;
    }

    /// What one group of guardians brings. Bit i of `bitmap` names its guardian i, and the signatures follow in
    /// ascending bit order.
    struct Signers {
        uint256 bitmap;
        bytes signatures;
    }

    struct Bucket {
        uint128 available;
        uint64 at;
    }

    struct Current {
        Names names;
        uint32 set;
        /// The last sweep, proposal or acceptance.
        uint64 active;
    }

    struct Pending {
        Names names;
        uint64 since;
        /// Named by the recovery holders, and not by the guardians themselves.
        bool recovery;
    }

    /// The groups in the order of their encoding.
    enum Group {
        Operators,
        Cosigners,
        Recovery
    }

    uint256 private constant WEI_PER_UNIT = 1e11;
    /// Half the order of secp256k1. The other half gives a second signature for the same message.
    uint256 private constant HALF_ORDER = 0x7fffffffffffffffffffffffffffffff5d576e7357a4501ddfe92f46681b20a0;

    /// Three quorums and three sizes.
    uint256 private constant HEAD = 6;
    /// The longest that signatures for anything but a release are good.
    uint256 private constant LONGEST = 7 days;

    uint256 private constant RELEASE = 2;
    uint256 private constant SWEEP = 3;
    uint256 private constant PROPOSE = 4;
    uint256 private constant ACCEPT = 5;
    uint256 private constant RECOVER = 6;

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
    uint256 public immutable minimum;
    uint256 public immutable maximum;
    uint256 public immutable burst;
    uint256 public immutable perDay;
    uint256 public immutable quiet;
    uint256 public immutable delay;
    /// The first block with events of this vault.
    uint256 public immutable madeAt;

    Bucket private bucket;
    Current private current;
    Pending private next;
    mapping(bytes32 id => bool) public paid;
    uint256 public deposits;

    event Guardians(uint32 indexed set, bytes groups);
    event Proposed(bool indexed recovery, bytes groups);
    event RecoveryStopped();
    event Refunded(bytes32 indexed commit, address indexed to, uint256 amount);
    event Deposit(uint256 indexed number, bytes32 indexed commit, uint256 units);
    event Released(bytes32 indexed id, address indexed recipient, uint256 units);

    error BadSettings();
    error BelowMinimum();
    error BadGroups();
    error BadExpiry();
    error NotYours();
    error NothingThere();
    error NotQuiet();
    error NothingPending();
    error AlreadyPending();
    error TooEarly();
    error WrongQuorum();
    error BadSignature();
    error AlreadyPaid();
    error BadRecipient();
    error OverLimit();
    error PaymentFailed();

    constructor(Settings memory s) {
        // Half of the smallest amount that is split still has to be a deposit.
        if (s.minimum == 0 || s.maximum < 2 * s.minimum || s.burst < s.maximum || s.perDay == 0) revert BadSettings();
        if (s.quiet == 0 || s.delay == 0) revert BadSettings();
        if (s.burst > type(uint64).max || s.perDay > type(uint64).max) revert BadSettings();

        stellar = s.stellar;
        gateway = s.gateway;
        minimum = s.minimum;
        maximum = s.maximum;
        burst = s.burst;
        perDay = s.perDay;
        quiet = s.quiet;
        delay = s.delay;
        madeAt = block.number;
        bucket = Bucket(uint128(s.burst), uint64(block.timestamp));
        checkGroups(s.groups);
        current = Current(new Names(s.groups), 1, uint64(block.timestamp));
        emit Guardians(1, s.groups);
    }

    /// Takes everything at the deposit address of `commit`. Both groups sign, so that coins only come in while somebody
    /// is there to credit them. More than `maximum` becomes several deposits of about the same size, so that none is
    /// left below the minimum. What is below one unit stays here without a record.
    function sweep(bytes32 commit, uint64 expiry, Signers calldata operators, Signers calldata cosigners) external {
        checkGuardians(orderDigest(SWEEP, commit, expiry), operators, cosigners);
        noteSign();
        uint256 units = collect(commit) / WEI_PER_UNIT;
        if (units < minimum) revert BelowMinimum();

        uint256 parts = (units - 1) / maximum + 1;
        uint256 number = deposits;
        deposits = number + parts;
        for (uint256 i; i < parts; ++i) {
            emit Deposit(number + i, commit, units / parts + (i < units % parts ? 1 : 0));
        }
    }

    /// Gives what is at a deposit address back to the address that its commit names. It needs nobody's permission:
    /// only coins that are inside the vault are ever credited, and these are not.
    function refund(bytes32 inner, bytes32 to) external {
        if (bytes32(uint256(uint160(msg.sender))) != to) revert NotYours();
        bytes32 commit = keccak256(abi.encode(inner, to));
        uint256 amount = collect(commit);
        if (amount == 0) revert NothingThere();
        emit Refunded(commit, msg.sender, amount);
        pay(msg.sender, amount);
    }

    /// Pays a withdrawal that both groups signed. Anybody may bring it, at any time, so it is no sign that the guardians
    /// are still there.
    function release(
        bytes32 id,
        bytes32 recipient,
        uint256 units,
        Signers calldata operators,
        Signers calldata cosigners
    ) external {
        if (recipient == 0 || uint256(recipient) >> 160 != 0) revert BadRecipient();
        if (paid[id]) revert AlreadyPaid();
        checkGuardians(releaseDigest(id, recipient, units), operators, cosigners);

        uint256 available = releasable();
        if (units > available) revert OverLimit();
        paid[id] = true;
        bucket.available = uint128(available - units);
        bucket.at = uint64(block.timestamp);

        address to = address(uint160(uint256(recipient)));
        emit Released(id, to, units);
        pay(to, units * WEI_PER_UNIT);
    }

    /// The guardians name the next ones, who take over with `accept`. A later proposal takes the place of this one.
    /// `encoded` has the three quorums, the three sizes, one byte each, and 20 bytes for each name: operators, then
    /// co-signers, then recovery holders.
    function propose(bytes calldata encoded, uint64 expiry, Signers calldata operators, Signers calldata cosigners)
        external
    {
        checkGuardians(orderDigest(PROPOSE, keccak256(encoded), expiry), operators, cosigners);
        noteSign();
        name(encoded, false);
    }

    /// Makes the pending guardians the current ones. They sign it themselves, for the number that their set will have,
    /// so that nobody takes over who cannot sign. What the ones before them signed is worth nothing afterwards.
    function accept(uint64 expiry, Signers calldata operators, Signers calldata cosigners) external {
        Pending memory p = next;
        if (p.since == 0) revert NothingPending();
        if (p.recovery && block.timestamp - p.since < delay) revert TooEarly();
        bytes memory encoded = read(p.names);
        uint32 set = current.set + 1;
        bytes32 signed = orderDigest(ACCEPT, keccak256(encoded), expiry, set);
        checkSignatures(signed, encoded, Group.Operators, operators);
        checkSignatures(signed, encoded, Group.Cosigners, cosigners);

        delete next;
        current = Current(p.names, set, uint64(block.timestamp));
        emit Guardians(set, encoded);
    }

    /// The recovery holders name new guardians after a long time without a sign of the current ones. It counts only
    /// after `delay`, and a sweep or a proposal until then stops it.
    function recover(bytes calldata encoded, uint64 expiry, Signers calldata holders) external {
        if (block.timestamp - current.active < quiet) revert NotQuiet();
        bytes32 hash = keccak256(encoded);
        checkSignatures(orderDigest(RECOVER, hash, expiry), groups(), Group.Recovery, holders);
        // Otherwise anybody could bring the same signatures again and have the delay start anew.
        if (next.recovery && keccak256(read(next.names)) == hash) revert AlreadyPending();
        name(encoded, true);
    }

    /// What the bucket holds now. It refills a little every second, like the issuer's on Stellar.
    function releasable() public view returns (uint256) {
        uint256 refilled = bucket.available + perDay * (block.timestamp - bucket.at) / 1 days;
        return refilled < burst ? refilled : burst;
    }

    /// The current guardians, encoded as in `propose`.
    function groups() public view returns (bytes memory) {
        return read(current.names);
    }

    /// The number of the current guardians. It starts at 1.
    function guardianSet() external view returns (uint32) {
        return current.set;
    }

    /// The guardians that wait for `accept`, since when, and whether the recovery holders named them, in which case
    /// `delay` has to pass. All empty if there are none.
    function pending() external view returns (bytes memory encoded, uint64 since, bool recovery) {
        if (next.since != 0) return (read(next.names), next.since, next.recovery);
    }

    /// When the guardians last gave a sign: a sweep, a proposal or an acceptance.
    function active() external view returns (uint64) {
        return current.active;
    }

    function depositAddress(bytes32 commit) external view returns (address) {
        bytes32 hash = keccak256(abi.encodePacked(bytes1(0xff), address(this), commit, keccak256(initCode())));
        return address(uint160(uint256(hash)));
    }

    /// PUSH20 of this vault, then SELFDESTRUCT.
    function initCode() private view returns (bytes memory) {
        return abi.encodePacked(bytes1(0x73), address(this), bytes1(0xff));
    }

    /// Moves everything at the deposit address of `commit` in here and tells how much that was.
    function collect(bytes32 commit) private returns (uint256) {
        uint256 before = address(this).balance;
        bytes memory code = initCode();
        assembly ("memory-safe") {
            // The contract destroys itself at once, which leaves the address free for the next time.
            pop(create2(0, add(code, 32), mload(code), commit))
        }
        return address(this).balance - before;
    }

    function pay(address to, uint256 amount) private {
        (bool ok,) = to.call{value: amount}("");
        if (!ok) revert PaymentFailed();
    }

    function name(bytes calldata encoded, bool recovery) private {
        checkGroups(encoded);
        next = Pending(new Names(encoded), uint64(block.timestamp), recovery);
        emit Proposed(recovery, encoded);
    }

    function read(Names names) private view returns (bytes memory encoded) {
        uint256 size = address(names).code.length - 1;
        encoded = new bytes(size);
        assembly ("memory-safe") {
            extcodecopy(names, add(encoded, 32), 1, size)
        }
    }

    function releaseDigest(bytes32 id, bytes32 recipient, uint256 units) private view returns (bytes32) {
        bytes32 source = keccak256(abi.encode(SOURCE_TYPE, stellar, gateway, id, 0));
        return digest(RELEASE, source, units, keccak256(abi.encode(recipient)), current.set, type(uint64).max);
    }

    function orderDigest(uint256 action, bytes32 id, uint64 expiry) private view returns (bytes32) {
        return orderDigest(action, id, expiry, current.set);
    }

    /// Anything but a release: from this vault to itself, of nothing to nobody, and only good for a few days.
    function orderDigest(uint256 action, bytes32 id, uint64 expiry, uint32 set) private view returns (bytes32) {
        if (expiry < block.timestamp || expiry > block.timestamp + LONGEST) revert BadExpiry();
        bytes32 source = keccak256(abi.encode(SOURCE_TYPE, block.chainid, address(this), id, 0));
        return digest(action, source, 0, keccak256(""), set, expiry);
    }

    function digest(uint256 action, bytes32 source, uint256 units, bytes32 recipient, uint32 set, uint64 expiry)
        private
        view
        returns (bytes32)
    {
        bytes32 asset = keccak256(abi.encode(ASSET_TYPE, block.chainid, keccak256("")));
        bytes memory head = abi.encode(TRANSFER_TYPE, action, source, block.chainid, address(this));
        bytes memory tail = abi.encode(asset, units, recipient, set, expiry);
        return keccak256(abi.encodePacked(hex"1901", DOMAIN, keccak256(bytes.concat(head, tail))));
    }

    /// The length follows from the sizes, so no two lists have the same encoding. Each group is strictly ascending from
    /// above zero, so no name is zero or there twice, and no name is in two groups.
    function checkGroups(bytes memory encoded) private pure {
        if (encoded.length < HEAD) revert BadGroups();
        uint256 total;
        for (uint256 g; g < 3; ++g) {
            uint256 quorum = uint8(encoded[g]);
            uint256 size = uint8(encoded[g + 3]);
            if (quorum > size || quorum * 2 <= size) revert BadGroups();
            total += size;
        }
        if (encoded.length != HEAD + total * 20) revert BadGroups();

        uint256 start;
        for (uint256 g; g < 3; ++g) {
            uint256 end = start + uint8(encoded[g + 3]);
            address last;
            for (uint256 i = start; i < end; ++i) {
                address one = nameAt(encoded, i);
                if (one <= last) revert BadGroups();
                last = one;
                for (uint256 j; j < start; ++j) {
                    if (nameAt(encoded, j) == one) revert BadGroups();
                }
            }
            start = end;
        }
    }

    /// The name at this place, counted through all three groups.
    function nameAt(bytes memory encoded, uint256 place) private pure returns (address one) {
        assembly ("memory-safe") {
            one := shr(96, mload(add(add(encoded, 38), mul(place, 20))))
        }
    }

    function checkGuardians(bytes32 signed, Signers calldata operators, Signers calldata cosigners) private view {
        bytes memory encoded = groups();
        checkSignatures(signed, encoded, Group.Operators, operators);
        checkSignatures(signed, encoded, Group.Cosigners, cosigners);
    }

    /// Both groups signed an order a few days ago at most, so they are there: nobody has to recover the vault from them.
    function noteSign() private {
        current.active = uint64(block.timestamp);
        if (next.recovery) {
            delete next;
            emit RecoveryStopped();
        }
    }

    function checkSignatures(bytes32 signed, bytes memory encoded, Group group, Signers calldata signers) private pure {
        uint256 quorum = uint8(encoded[uint256(group)]);
        uint256 size = uint8(encoded[uint256(group) + 3]);
        uint256 first;
        for (uint256 g; g < uint256(group); ++g) {
            first += uint8(encoded[g + 3]);
        }
        if (signers.signatures.length != quorum * 65 || signers.bitmap >> size != 0) revert WrongQuorum();
        uint256 used;
        for (uint256 i; i < size; ++i) {
            if (signers.bitmap >> i & 1 == 0) continue;
            if (used == quorum) revert WrongQuorum();
            bytes calldata one = signers.signatures[used * 65:(used + 1) * 65];
            ++used;
            bytes32 s = bytes32(one[32:64]);
            address signer = ecrecover(signed, uint8(one[64]), bytes32(one[:32]), s);
            // ecrecover answers zero for any v but 27 and 28, and no guardian is zero.
            if (uint256(s) > HALF_ORDER || signer != nameAt(encoded, first + i)) revert BadSignature();
        }
        if (used != quorum) revert WrongQuorum();
    }
}

/// Keeps encoded guardians as the code of a contract, behind a byte that stops whoever calls it. A release reads all
/// the names, which would cost a slot of storage each otherwise.
contract Names {
    constructor(bytes memory encoded) {
        bytes memory code = bytes.concat(hex"00", encoded);
        assembly ("memory-safe") {
            return(add(code, 32), mload(code))
        }
    }
}
