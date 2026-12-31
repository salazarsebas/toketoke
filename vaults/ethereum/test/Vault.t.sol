// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.33;

import {Vault} from "../src/Vault.sol";

/// The few cheatcodes that the tests need, so that there is nothing to fetch.
interface Vm {
    function chainId(uint256) external;
    function warp(uint256) external;
    function roll(uint256) external;
    function etch(address, bytes calldata) external;
    function deal(address, uint256) external;
    function expectRevert(bytes4) external;
    function sign(uint256, bytes32) external pure returns (uint8, bytes32, bytes32);
    function addr(uint256) external pure returns (address);
    function readFile(string calldata) external view returns (string memory);
    function parseBytes(string calldata) external pure returns (bytes memory);
    function parseUint(string calldata) external pure returns (uint256);
    function parseJsonString(string calldata, string calldata) external pure returns (string memory);
    function parseJsonStringArray(string calldata, string calldata) external pure returns (string[] memory);
    function parseJsonUint(string calldata, string calldata) external pure returns (uint256);
    function toString(uint256) external pure returns (string memory);
}

contract Greedy {
    receive() external payable {
        revert();
    }
}

contract VaultTest {
    Vm private constant vm = Vm(address(uint160(uint256(keccak256("hevm cheat code")))));
    uint256 private constant UNIT = 1e11;
    uint256 private constant MINIMUM = 10_000;
    uint256 private constant MAXIMUM = 10_000_000;
    uint256 private constant BURST = 20_000_000;
    uint256 private constant PER_DAY = 86_400_000;

    Vault private vault;
    Vault.Settings private settings;
    uint256[] private operatorKeys;
    uint256[] private cosignerKeys;
    bytes32 private id;
    bytes32 private recipient;
    uint256 private units;
    bytes32 private vectorDigest;
    bytes[] private operatorSignatures;
    bytes[] private cosignerSignatures;

    function setUp() public {
        string memory json = vm.readFile("../../crates/chains/vectors/vault.json");
        for (uint256 i; i < 7; ++i) {
            operatorKeys.push(word(json, string.concat(".operators[", vm.toString(i), "].key")));
            settings.operators.push(vm.addr(operatorKeys[i]));
        }
        for (uint256 i; i < 3; ++i) {
            cosignerKeys.push(word(json, string.concat(".cosigners[", vm.toString(i), "].key")));
            settings.cosigners.push(vm.addr(cosignerKeys[i]));
        }
        settings.operatorQuorum = 5;
        settings.cosignerQuorum = 2;
        settings.stellar = bytes32(word(json, ".cases[0].stellar_network"));
        settings.gateway = bytes32(word(json, ".cases[0].gateway"));
        settings.minimum = MINIMUM;
        settings.maximum = MAXIMUM;
        settings.burst = BURST;
        settings.perDay = PER_DAY;

        id = bytes32(word(json, ".cases[0].release.id"));
        recipient = bytes32(word(json, ".cases[0].release.recipient"));
        units = vm.parseJsonUint(json, ".cases[0].release.units");
        vectorDigest = bytes32(word(json, ".cases[0].digest"));
        string[] memory list = vm.parseJsonStringArray(json, ".cases[0].operator_signatures");
        for (uint256 i; i < list.length; ++i) {
            operatorSignatures.push(vm.parseBytes(string.concat("0x", list[i])));
        }
        list = vm.parseJsonStringArray(json, ".cases[0].cosigner_signatures");
        for (uint256 i; i < list.length; ++i) {
            cosignerSignatures.push(vm.parseBytes(string.concat("0x", list[i])));
        }

        vm.chainId(word(json, ".cases[0].network"));
        vm.warp(1_700_000_000);
        vault = deployAt(address(uint160(word(json, ".cases[0].vault"))), settings);
        vm.deal(address(vault), 100_000_000 * UNIT);
    }

    // Releases.

    function test_the_vectors_are_paid() public {
        address to = address(uint160(uint256(recipient)));
        uint256 before = to.balance;
        // Any five and any two.
        send(vault, id, recipient, units, vectors(true, 0x1f), vectors(false, 0x3));
        require(to.balance - before == units * UNIT && vault.paid(id));
        require(vault.releasable() == BURST - units);
        require(digest(vault, id, recipient, units) == vectorDigest);
    }

    function test_the_last_guardians_count_too() public {
        send(vault, id, recipient, units, vectors(true, 0x7c), vectors(false, 0x6));
    }

    function test_paid_once() public {
        send(vault, id, recipient, units, vectors(true, 0x1f), vectors(false, 0x3));
        vm.warp(block.timestamp + 1 days);
        vm.expectRevert(Vault.AlreadyPaid.selector);
        send(vault, id, recipient, units, vectors(true, 0x1f), vectors(false, 0x3));
    }

    function test_one_signature_too_few_or_too_many() public {
        refused(vectors(true, 0x0f), vectors(false, 0x3), Vault.WrongQuorum.selector);
        refused(vectors(true, 0x3f), vectors(false, 0x3), Vault.WrongQuorum.selector);
        refused(vectors(true, 0x1f), vectors(false, 0x1), Vault.WrongQuorum.selector);
        refused(vectors(true, 0x1f), vectors(false, 0x7), Vault.WrongQuorum.selector);
        // Five signatures for six or four names.
        Vault.Group memory group = vectors(true, 0x1f);
        group.bitmap = 0x3f;
        refused(group, vectors(false, 0x3), Vault.WrongQuorum.selector);
        group.bitmap = 0x0f;
        refused(group, vectors(false, 0x3), Vault.WrongQuorum.selector);
        // A name beyond the list.
        group.bitmap = 0x8f;
        refused(group, vectors(false, 0x3), Vault.WrongQuorum.selector);
    }

    function test_an_outsider_is_refused() public {
        Vault.Group memory group = vectors(true, 0x1f);
        group.signatures = bytes.concat(sign(1234, vectorDigest), slice(group.signatures, 1, 5));
        refused(group, vectors(false, 0x3), Vault.BadSignature.selector);
        // A co-signer is an outsider among the operators.
        group.signatures = bytes.concat(cosignerSignatures[0], slice(group.signatures, 1, 5));
        refused(group, vectors(false, 0x3), Vault.BadSignature.selector);
    }

    function test_the_same_guardian_twice_is_refused() public {
        Vault.Group memory group = vectors(true, 0x1f);
        group.signatures = bytes.concat(operatorSignatures[0], operatorSignatures[0], slice(group.signatures, 2, 5));
        refused(group, vectors(false, 0x3), Vault.BadSignature.selector);
    }

    function test_the_second_signature_of_a_message_is_refused() public {
        bytes memory one = operatorSignatures[0];
        bytes32 r;
        bytes32 s;
        uint8 v;
        assembly {
            r := mload(add(one, 32))
            s := mload(add(one, 64))
            v := byte(0, mload(add(one, 96)))
        }
        uint256 order = 0xfffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364141;
        Vault.Group memory group = vectors(true, 0x1f);
        group.signatures =
            bytes.concat(r, bytes32(order - uint256(s)), bytes1(v == 27 ? 28 : 27), slice(group.signatures, 1, 5));
        refused(group, vectors(false, 0x3), Vault.BadSignature.selector);
    }

    function test_a_changed_release_is_refused() public {
        Vault.Group memory o = vectors(true, 0x1f);
        Vault.Group memory c = vectors(false, 0x3);
        vm.expectRevert(Vault.BadSignature.selector);
        send(vault, keccak256("other"), recipient, units, o, c);
        vm.expectRevert(Vault.BadSignature.selector);
        send(vault, id, bytes32(uint256(0xbeef)), units, o, c);
        vm.expectRevert(Vault.BadSignature.selector);
        send(vault, id, recipient, units + 1, o, c);
    }

    function test_another_gateway_network_or_vault_is_refused() public {
        settings.gateway = keccak256("other");
        Vault other = deployAt(address(vault), settings);
        vm.expectRevert(Vault.BadSignature.selector);
        send(other, id, recipient, units, vectors(true, 0x1f), vectors(false, 0x3));

        settings.gateway = vault.gateway();
        other = deployAt(address(0xabc), settings);
        vm.expectRevert(Vault.BadSignature.selector);
        send(other, id, recipient, units, vectors(true, 0x1f), vectors(false, 0x3));

        vm.chainId(1);
        refused(vectors(true, 0x1f), vectors(false, 0x3), Vault.BadSignature.selector);
    }

    function test_other_lists_or_quorums_are_refused() public {
        Vault.Group memory group = vectors(true, 0x0f);
        group.quorum = 4;
        refused(group, vectors(false, 0x3), Vault.WrongGuardians.selector);
        group = vectors(true, 0x1f);
        group.keys[6] = vm.addr(1234);
        refused(group, vectors(false, 0x3), Vault.WrongGuardians.selector);
    }

    function test_a_recipient_that_is_no_address_is_refused() public {
        vm.expectRevert(Vault.BadRecipient.selector);
        send(vault, id, recipient | bytes32(uint256(1) << 160), units, vectors(true, 0x1f), vectors(false, 0x3));
        vm.expectRevert(Vault.BadRecipient.selector);
        payOn(vault, id, 0, units);
    }

    function test_a_failed_payment_changes_nothing() public {
        bytes32 to = bytes32(uint256(uint160(address(new Greedy()))));
        vm.expectRevert(Vault.PaymentFailed.selector);
        payOn(vault, id, to, units);
        require(!vault.paid(id) && vault.releasable() == BURST);
    }

    function test_the_bucket_empties_and_refills() public {
        payOn(vault, keccak256("a"), recipient, BURST);
        require(vault.releasable() == 0);
        vm.expectRevert(Vault.OverLimit.selector);
        payOn(vault, keccak256("b"), recipient, 1);
        vm.warp(block.timestamp + 7);
        require(vault.releasable() == 7 * PER_DAY / 1 days);
        vm.expectRevert(Vault.OverLimit.selector);
        payOn(vault, keccak256("b"), recipient, 7001);
        payOn(vault, keccak256("b"), recipient, 7000);
        vm.warp(block.timestamp + 30 days);
        require(vault.releasable() == BURST);
    }

    // Deposits.

    // A second deposit to the same address needs a second transaction, so the test against a node covers it.

    function test_below_the_minimum_stays_at_the_address() public {
        bytes32 commit = keccak256("commit");
        address at = vault.depositAddress(commit);
        vm.deal(at, MINIMUM * UNIT - 1);
        vm.expectRevert(Vault.BelowMinimum.selector);
        vault.sweep(commit);
        require(at.balance == MINIMUM * UNIT - 1);
    }

    function test_above_the_maximum_becomes_several_deposits() public {
        bytes32 commit = keccak256("commit");
        vm.deal(vault.depositAddress(commit), (2 * MAXIMUM + 1) * UNIT);
        vault.sweep(commit);
        require(vault.deposits() == 3);
    }

    function test_coins_sent_to_the_vault_itself_come_back() public {
        vm.deal(address(this), 1 ether);
        (bool ok,) = address(vault).call{value: 1}("");
        require(!ok);
    }

    // Settings.

    function test_bad_settings_are_refused() public {
        Vault.Settings memory s = settings;
        s.operatorQuorum = 3;
        bad(s);
        s = settings;
        s.cosignerQuorum = 4;
        bad(s);
        s = settings;
        s.operators[1] = s.operators[0];
        bad(s);
        s = settings;
        (s.operators[0], s.operators[1]) = (s.operators[1], s.operators[0]);
        bad(s);
        s = settings;
        s.cosigners[0] = address(0);
        bad(s);
        s = settings;
        s.cosigners = new address[](1);
        s.cosigners[0] = s.operators[3];
        s.cosignerQuorum = 1;
        bad(s);
        s = settings;
        s.cosigners = new address[](0);
        s.cosignerQuorum = 0;
        bad(s);
        s = settings;
        s.minimum = 0;
        bad(s);
        s = settings;
        s.maximum = 2 * s.minimum - 1;
        bad(s);
        s = settings;
        s.burst = s.maximum - 1;
        bad(s);
        s = settings;
        s.perDay = 0;
        bad(s);
    }

    // Helpers.

    function bad(Vault.Settings memory s) private {
        vm.expectRevert(Vault.BadSettings.selector);
        new Vault(s);
    }

    /// Like `new Vault`, at an address of our choice, which the vectors fix.
    function deployAt(address at, Vault.Settings memory s) private returns (Vault) {
        vm.etch(at, abi.encodePacked(type(Vault).creationCode, abi.encode(s)));
        (bool ok, bytes memory code) = at.call("");
        require(ok);
        vm.etch(at, code);
        return Vault(at);
    }

    function send(
        Vault to,
        bytes32 of_,
        bytes32 who,
        uint256 amount,
        Vault.Group memory operators,
        Vault.Group memory cosigners
    ) private {
        to.release(of_, who, amount, operators, cosigners);
    }

    function refused(Vault.Group memory operators, Vault.Group memory cosigners, bytes4 error) private {
        vm.expectRevert(error);
        send(vault, id, recipient, units, operators, cosigners);
    }

    /// Releases with fresh signatures of the first guardians.
    function payOn(Vault to, bytes32 of_, bytes32 who, uint256 amount) private {
        bytes32 signed = digest(to, of_, who, amount);
        Vault.Group memory operators = vectors(true, 0x1f);
        Vault.Group memory cosigners = vectors(false, 0x3);
        operators.signatures = "";
        cosigners.signatures = "";
        for (uint256 i; i < 5; ++i) {
            operators.signatures = bytes.concat(operators.signatures, sign(operatorKeys[i], signed));
        }
        for (uint256 i; i < 2; ++i) {
            cosigners.signatures = bytes.concat(cosigners.signatures, sign(cosignerKeys[i], signed));
        }
        send(to, of_, who, amount, operators, cosigners);
    }

    /// The signatures of the vectors for the guardians that `bitmap` names.
    function vectors(bool isOperators, uint256 bitmap) private view returns (Vault.Group memory group) {
        group.keys = isOperators ? settings.operators : settings.cosigners;
        group.quorum = isOperators ? 5 : 2;
        group.bitmap = bitmap;
        for (uint256 i; i < group.keys.length; ++i) {
            if (bitmap >> i & 1 == 1) {
                group.signatures =
                    bytes.concat(group.signatures, isOperators ? operatorSignatures[i] : cosignerSignatures[i]);
            }
        }
    }

    function sign(uint256 key, bytes32 signed) private pure returns (bytes memory) {
        (uint8 v, bytes32 r, bytes32 s) = vm.sign(key, signed);
        return abi.encodePacked(r, s, v);
    }

    /// Signatures `from` to `to` of a list.
    function slice(bytes memory list, uint256 from, uint256 to) private pure returns (bytes memory out) {
        out = new bytes((to - from) * 65);
        for (uint256 i; i < out.length; ++i) {
            out[i] = list[from * 65 + i];
        }
    }

    function digest(Vault of_, bytes32 key, bytes32 who, uint256 amount) private view returns (bytes32) {
        bytes memory sourceType = "SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)";
        bytes32 source = keccak256(abi.encode(keccak256(sourceType), settings.stellar, settings.gateway, key, 0));
        bytes32 asset =
            keccak256(abi.encode(keccak256("Asset(bytes32 network,bytes token)"), block.chainid, keccak256("")));
        bytes32 transferType = keccak256(
            bytes.concat(
                "TransferAttestation(uint8 action,SourceEvent source,bytes32 destinationNetwork,"
                "bytes32 destinationContract,bytes32 asset,uint256 amount,bytes recipient,uint32 guardianSet,uint64 expiry)",
                sourceType
            )
        );
        bytes memory head = abi.encode(transferType, 2, source, block.chainid, address(of_));
        bytes memory tail = abi.encode(asset, amount, keccak256(abi.encode(who)), 1, type(uint64).max);
        bytes32 domain = keccak256(
            abi.encode(keccak256("EIP712Domain(string name,string version)"), keccak256("toketoke"), keccak256("1"))
        );
        return keccak256(abi.encodePacked(hex"1901", domain, keccak256(bytes.concat(head, tail))));
    }

    function word(string memory json, string memory path) private pure returns (uint256) {
        return vm.parseUint(string.concat("0x", vm.parseJsonString(json, path)));
    }
}
