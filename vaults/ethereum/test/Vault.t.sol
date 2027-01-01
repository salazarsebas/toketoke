// SPDX-License-Identifier: Apache-2.0
pragma solidity 0.8.33;

import {Vault} from "../src/Vault.sol";

/// The few cheatcodes that the tests need, so that there is nothing to fetch.
interface Vm {
    function chainId(uint256) external;
    function warp(uint256) external;
    function prank(address) external;
    function resetNonce(address) external;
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

/// Does something of our choice in the vault while the vault is paying it, once.
contract Nosy {
    Vault private immutable vault;
    bytes[] private calls;
    uint256 public refused;

    constructor(Vault vault_) {
        vault = vault_;
    }

    function plan(bytes memory call) external {
        calls.push(call);
    }

    function refund(bytes32 inner) external {
        vault.refund(inner, bytes32(uint256(uint160(address(this)))));
    }

    receive() external payable {
        bytes[] memory all = calls;
        delete calls;
        for (uint256 i; i < all.length; ++i) {
            (bool ok,) = address(vault).call(all[i]);
            if (!ok) ++refused;
        }
    }
}

contract VaultTest {
    Vm private constant vm = Vm(address(uint160(uint256(keccak256("hevm cheat code")))));
    uint256 private constant UNIT = 1e11;
    uint256 private constant MINIMUM = 10_000;
    uint256 private constant MAXIMUM = 10_000_000;
    uint256 private constant BURST = 20_000_000;
    uint256 private constant PER_DAY = 86_400_000;
    uint256 private constant QUIET = 182 days;
    uint256 private constant DELAY = 14 days;
    /// Of the vectors.
    uint256 private constant NOW = 1_800_000_000;

    uint256 private constant RELEASE = 2;
    uint256 private constant SWEEP = 3;
    uint256 private constant PROPOSE = 4;
    uint256 private constant ACCEPT = 5;
    uint256 private constant RECOVER = 6;

    /// The secret keys of three groups, and the groups as the vault knows them.
    struct Keys {
        uint256[] operators;
        uint256[] cosigners;
        uint256[] recovery;
        uint256[3] quorums;
        bytes groups;
    }

    /// The fields of a message that differ from one to another.
    struct Order {
        uint256 action;
        bytes32 sourceNetwork;
        bytes32 emitter;
        bytes32 id;
        uint256 index;
        uint256 network;
        address vault;
        uint256 units;
        bytes recipient;
        uint256 set;
        uint256 expiry;
    }

    Vault private vault;
    Vault.Settings private settings;
    Keys private ours;
    Keys private theirs;
    string private json;
    bytes32 private id;
    bytes32 private recipient;
    uint256 private units;
    bytes32 private vectorDigest;
    bytes[] private operatorSignatures;
    bytes[] private cosignerSignatures;

    function setUp() public {
        json = vm.readFile("../../crates/chains/vectors/vault.json");
        readKeys(ours, "", 7, 3, 5);
        readKeys(theirs, ".next", 5, 4, 3);
        settings.groups = ours.groups;
        settings.stellar = bytes32(word(".cases[0].stellar_network"));
        settings.gateway = bytes32(word(".cases[0].gateway"));
        settings.minimum = MINIMUM;
        settings.maximum = MAXIMUM;
        settings.burst = BURST;
        settings.perDay = PER_DAY;
        settings.quiet = QUIET;
        settings.delay = DELAY;

        id = bytes32(word(".cases[0].release.id"));
        recipient = bytes32(word(".cases[0].release.recipient"));
        units = vm.parseJsonUint(json, ".cases[0].release.units");
        vectorDigest = bytes32(word(".cases[0].digest"));
        operatorSignatures = list(".cases[0].operator_signatures");
        cosignerSignatures = list(".cases[0].cosigner_signatures");

        vm.chainId(word(".cases[0].network"));
        vm.warp(NOW);
        vault = deployAt(address(uint160(word(".cases[0].vault"))), settings);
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
        require(digest(releaseOrder(id, recipient, units)) == vectorDigest);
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
        Vault.Signers memory group = vectors(true, 0x1f);
        group.bitmap = 0x3f;
        refused(group, vectors(false, 0x3), Vault.WrongQuorum.selector);
        group.bitmap = 0x0f;
        refused(group, vectors(false, 0x3), Vault.WrongQuorum.selector);
        // A name beyond the list.
        group.bitmap = 0x8f;
        refused(group, vectors(false, 0x3), Vault.WrongQuorum.selector);
        group.bitmap = 0x9f;
        refused(group, vectors(false, 0x3), Vault.WrongQuorum.selector);
    }

    function test_an_outsider_is_refused() public {
        Vault.Signers memory group = vectors(true, 0x1f);
        group.signatures = bytes.concat(sign(1234, vectorDigest), slice(group.signatures, 1, 5));
        refused(group, vectors(false, 0x3), Vault.BadSignature.selector);
        // A co-signer is an outsider among the operators.
        group.signatures = bytes.concat(cosignerSignatures[0], slice(group.signatures, 1, 5));
        refused(group, vectors(false, 0x3), Vault.BadSignature.selector);
    }

    function test_the_same_guardian_twice_is_refused() public {
        Vault.Signers memory group = vectors(true, 0x1f);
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
        uint256 curve = 0xfffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364141;
        Vault.Signers memory group = vectors(true, 0x1f);
        group.signatures =
            bytes.concat(r, bytes32(curve - uint256(s)), bytes1(v == 27 ? 28 : 27), slice(group.signatures, 1, 5));
        refused(group, vectors(false, 0x3), Vault.BadSignature.selector);
    }

    function test_a_changed_release_is_refused() public {
        Vault.Signers memory o = vectors(true, 0x1f);
        Vault.Signers memory c = vectors(false, 0x3);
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

        settings.gateway = bytes32(word(".cases[0].gateway"));
        other = deployAt(address(0xabc), settings);
        vm.expectRevert(Vault.BadSignature.selector);
        send(other, id, recipient, units, vectors(true, 0x1f), vectors(false, 0x3));

        vm.chainId(1);
        refused(vectors(true, 0x1f), vectors(false, 0x3), Vault.BadSignature.selector);
    }

    function test_a_recipient_that_is_no_address_is_refused() public {
        vm.expectRevert(Vault.BadRecipient.selector);
        send(vault, id, recipient | bytes32(uint256(1) << 160), units, vectors(true, 0x1f), vectors(false, 0x3));
        vm.expectRevert(Vault.BadRecipient.selector);
        this.payOn(vault, id, 0, units);
    }

    function test_a_failed_payment_changes_nothing() public {
        bytes32 to = bytes32(uint256(uint160(address(new Greedy()))));
        vm.expectRevert(Vault.PaymentFailed.selector);
        this.payOn(vault, id, to, units);
        require(!vault.paid(id) && vault.releasable() == BURST);
    }

    function test_the_bucket_empties_and_refills() public {
        payOn(vault, keccak256("a"), recipient, BURST);
        require(vault.releasable() == 0);
        vm.expectRevert(Vault.OverLimit.selector);
        this.payOn(vault, keccak256("b"), recipient, 1);
        vm.warp(block.timestamp + 7);
        require(vault.releasable() == 7 * PER_DAY / 1 days);
        vm.expectRevert(Vault.OverLimit.selector);
        this.payOn(vault, keccak256("b"), recipient, 7001);
        payOn(vault, keccak256("b"), recipient, 7000);
        require(vault.releasable() == 0);
        vm.warp(block.timestamp + 30 days);
        require(vault.releasable() == BURST);
    }

    // Deposits.

    function test_the_same_address_again() public {
        bytes32 commit = keccak256("commit");
        address at = vault.depositAddress(commit);
        for (uint256 i; i < 2; ++i) {
            vm.deal(at, MINIMUM * UNIT + 1);
            sweep(commit);
            require(at.balance == 0 && vault.deposits() == i + 1);
            endTransaction(at);
        }
        require(address(vault).balance == 100_000_000 * UNIT + 2 * (MINIMUM * UNIT + 1));
    }

    function test_below_the_minimum_stays_at_the_address() public {
        bytes32 commit = keccak256("commit");
        address at = vault.depositAddress(commit);
        vm.deal(at, MINIMUM * UNIT - 1);
        (Vault.Signers memory o, Vault.Signers memory c) = both(ours, order(SWEEP, commit));
        vm.expectRevert(Vault.BelowMinimum.selector);
        vault.sweep(commit, soon(), o, c);
        require(at.balance == MINIMUM * UNIT - 1);
    }

    function test_above_the_maximum_becomes_several_deposits() public {
        bytes32 commit = keccak256("commit");
        vm.deal(vault.depositAddress(commit), (2 * MAXIMUM + 1) * UNIT);
        sweep(commit);
        require(vault.deposits() == 3);
    }

    function test_coins_sent_to_the_vault_itself_come_back() public {
        vm.deal(address(this), 1 ether);
        (bool ok,) = address(vault).call{value: 1}("");
        require(!ok);
    }

    function test_a_sweep_needs_both_groups() public {
        bytes32 commit = keccak256("commit");
        vm.deal(vault.depositAddress(commit), MINIMUM * UNIT);
        bytes32 signed = digest(order(SWEEP, commit));
        Vault.Signers memory o = signers(ours.operators, 5, signed);
        Vault.Signers memory c = signers(ours.cosigners, 2, signed);
        vm.expectRevert(Vault.WrongQuorum.selector);
        vault.sweep(commit, soon(), signers(ours.operators, 4, signed), c);
        vm.expectRevert(Vault.WrongQuorum.selector);
        vault.sweep(commit, soon(), o, signers(ours.cosigners, 1, signed));
        // Recovery holders are outsiders in either group.
        vm.expectRevert(Vault.BadSignature.selector);
        vault.sweep(commit, soon(), signers(ours.recovery, 5, signed), c);
        vm.expectRevert(Vault.BadSignature.selector);
        vault.sweep(commit, soon(), o, signers(ours.recovery, 2, signed));
        vault.sweep(commit, soon(), o, c);
    }

    // Refunds.

    function test_a_refund_gives_all_of_it_back() public {
        address me = address(0xcafe);
        bytes32 to = bytes32(uint256(uint160(me)));
        bytes32 commit = keccak256(bytes.concat(keccak256("inner"), to));
        vm.warp(NOW + 1000 days);
        // Below the minimum and not a whole unit, then above the maximum.
        uint256[2] memory amounts = [uint256(7), (MAXIMUM + 1) * UNIT + 3];
        uint256 sum;
        for (uint256 i; i < 2; ++i) {
            vm.deal(vault.depositAddress(commit), amounts[i]);
            vm.prank(me);
            vault.refund(keccak256("inner"), to);
            sum += amounts[i];
            require(me.balance == sum && vault.depositAddress(commit).balance == 0);
            endTransaction(vault.depositAddress(commit));
        }
        // The vault is as before: no deposit, no sign of life, nothing out of the bucket.
        require(address(vault).balance == 100_000_000 * UNIT && vault.deposits() == 0);
        require(vault.releasable() == BURST && vault.active() == NOW);
        vm.expectRevert(Vault.NothingThere.selector);
        vm.prank(me);
        vault.refund(keccak256("inner"), to);
    }

    function test_the_vectors_name_the_deposit_addresses() public {
        for (uint256 i; i < 2; ++i) {
            string memory at = string.concat(".cases[0].deposits[", vm.toString(i), "]");
            address deposit = vault.depositAddress(bytes32(word(string.concat(at, ".commit"))));
            bytes32 to = bytes32(word(string.concat(at, ".refund")));
            bytes32 inner = bytes32(word(string.concat(at, ".inner")));
            vm.deal(deposit, 5);
            vm.prank(address(uint160(uint256(to))));
            vault.refund(inner, to);
            require(deposit.balance == 0);
        }
    }

    function test_nobody_else_gets_a_refund() public {
        address me = address(0xcafe);
        bytes32 to = bytes32(uint256(uint160(me)));
        vm.deal(vault.depositAddress(keccak256(bytes.concat(keccak256("inner"), to))), 5);
        vm.expectRevert(Vault.NotYours.selector);
        vault.refund(keccak256("inner"), to);
        // No 32 bytes but these are the address of the caller.
        vm.expectRevert(Vault.NotYours.selector);
        vm.prank(me);
        vault.refund(keccak256("inner"), to | bytes32(uint256(1) << 160));
    }

    function test_a_refund_that_is_not_taken_stays() public {
        address me = address(new Greedy());
        bytes32 to = bytes32(uint256(uint160(me)));
        address at = vault.depositAddress(keccak256(bytes.concat(keccak256("inner"), to)));
        vm.deal(at, 5);
        vm.expectRevert(Vault.PaymentFailed.selector);
        vm.prank(me);
        vault.refund(keccak256("inner"), to);
        require(at.balance == 5);
    }

    function test_calls_from_inside_a_refund() public {
        Nosy nosy = new Nosy(vault);
        bytes32 to = bytes32(uint256(uint160(address(nosy))));
        vm.deal(vault.depositAddress(keccak256(bytes.concat(bytes32("a"), to))), 5 * UNIT);
        vm.deal(vault.depositAddress(keccak256(bytes.concat(bytes32("b"), to))), 7 * UNIT);
        bytes32 commit = keccak256("commit");
        vm.deal(vault.depositAddress(commit), MINIMUM * UNIT);
        nosy.plan(abi.encodeCall(Vault.refund, ("a", to)));
        nosy.plan(abi.encodeCall(Vault.refund, ("b", to)));
        (Vault.Signers memory o, Vault.Signers memory c) = both(ours, order(SWEEP, commit));
        nosy.plan(abi.encodeCall(Vault.sweep, (commit, soon(), o, c)));
        nosy.refund("a");
        // Only the second refund of the same coins was refused.
        require(nosy.refused() == 1 && address(nosy).balance == 12 * UNIT);
        require(address(vault).balance == (100_000_000 + MINIMUM) * UNIT && vault.deposits() == 1);
    }

    function test_calls_from_inside_a_release() public {
        Nosy nosy = new Nosy(vault);
        bytes32 to = bytes32(uint256(uint160(address(nosy))));
        uint256 half = BURST / 2;
        (Vault.Signers memory o, Vault.Signers memory c) = both(ours, releaseOrder(id, to, half));
        nosy.plan(abi.encodeCall(Vault.release, (id, to, half, o, c)));
        (Vault.Signers memory o2, Vault.Signers memory c2) = both(ours, releaseOrder("b", to, half + 1));
        nosy.plan(abi.encodeCall(Vault.release, ("b", to, half + 1, o2, c2)));
        vm.deal(vault.depositAddress(keccak256(bytes.concat(bytes32("a"), to))), 5 * UNIT);
        nosy.plan(abi.encodeCall(Vault.refund, ("a", to)));
        send(vault, id, to, half, o, c);
        // It is not paid twice, and the bucket knows of it already.
        require(nosy.refused() == 2 && address(nosy).balance == (half + 5) * UNIT);
        require(address(vault).balance == (100_000_000 - half) * UNIT);
    }

    // Guardians.

    function test_the_orders_of_the_vectors() public {
        require(keccak256(ours.groups) == bytes32(word(".groups_hash")));
        bytes32 commit = bytes32(word(".cases[0].deposits[0].commit"));
        bytes32 hash = keccak256(theirs.groups);
        require(hash == bytes32(word(".next.groups_hash")));
        uint64 expiry = uint64(vm.parseJsonUint(json, ".cases[0].sweep.expiry"));
        string[4] memory names = [".cases[0].sweep", ".cases[0].propose", ".cases[0].accept", ".cases[0].recover"];
        for (uint256 i; i < 4; ++i) {
            Order memory o = order(SWEEP + i, i == 0 ? commit : hash);
            o.expiry = expiry;
            o.set = i == 2 ? 2 : 1;
            require(digest(o) == bytes32(word(string.concat(names[i], ".digest"))));
        }

        vm.deal(vault.depositAddress(commit), MINIMUM * UNIT);
        vault.sweep(commit, expiry, taken(names[0], "operator"), taken(names[0], "cosigner"));
        require(vault.deposits() == 1);
        vault.propose(theirs.groups, expiry, taken(names[1], "operator"), taken(names[1], "cosigner"));
        vault.accept(expiry, taken(names[2], "operator"), taken(names[2], "cosigner"));
        isCurrent(theirs, 2);

        vm.warp(NOW - QUIET);
        vault = deployAt(address(vault), settings);
        vm.warp(NOW);
        vault.recover(theirs.groups, expiry, taken(names[3], "recovery"));
        isPending(theirs, NOW, true);
    }

    function test_an_order_is_good_for_nothing_else() public {
        // A recovery needs quiet, and an acceptance something pending.
        vm.warp(NOW + QUIET);
        bytes32 hash = keccak256(theirs.groups);
        propose(theirs);
        vm.warp(NOW + 2 * QUIET);
        vm.deal(vault.depositAddress(hash), MINIMUM * UNIT);
        for (uint256 action = SWEEP; action <= RECOVER; ++action) {
            Keys memory keys = action == ACCEPT ? theirs : ours;
            for (uint256 other = 1; other <= RECOVER; ++other) {
                if (other == action) continue;
                Order memory wrong = order(action, hash);
                wrong.action = other;
                refusedOrder(action, keys, wrong);
            }
            for (uint256 field; field < 10; ++field) {
                Order memory o = order(action, hash);
                if (field == 0) o.sourceNetwork = settings.stellar;
                if (field == 1) o.emitter = settings.gateway;
                if (field == 2) o.id = "other";
                if (field == 3) o.index = 1;
                if (field == 4) o.network = 1;
                if (field == 5) o.vault = address(0xabc);
                if (field == 6) o.units = 1;
                if (field == 7) o.recipient = abi.encode(recipient);
                if (field == 8) o.set += 1;
                if (field == 9) o.set -= 1;
                refusedOrder(action, keys, o);
            }
        }
        // As they should be, all four are taken.
        bring(RECOVER, hash, soon(), ours, order(RECOVER, hash));
        bring(SWEEP, hash, soon(), ours, order(SWEEP, hash));
        bring(PROPOSE, hash, soon(), ours, order(PROPOSE, hash));
        bring(ACCEPT, hash, soon(), theirs, order(ACCEPT, hash));
    }

    function test_the_expiry_is_signed_and_bounded() public {
        vm.warp(NOW + QUIET);
        propose(theirs);
        uint256 time = NOW + 2 * QUIET;
        vm.warp(time);
        bytes32 hash = keccak256(theirs.groups);
        vm.deal(vault.depositAddress(hash), MINIMUM * UNIT);
        // The recovery comes first, before a sign of life, and the acceptance last.
        uint256[4] memory actions = [RECOVER, SWEEP, PROPOSE, ACCEPT];
        for (uint256 i; i < 4; ++i) {
            Keys memory keys = actions[i] == ACCEPT ? theirs : ours;
            Order memory o = order(actions[i], hash);
            // Signed for another day than the one that is claimed.
            vm.expectRevert(Vault.BadSignature.selector);
            this.bring(actions[i], hash, soon() - 1, keys, o);
            o.expiry = time - 1;
            vm.expectRevert(Vault.BadExpiry.selector);
            this.bring(actions[i], hash, uint64(o.expiry), keys, o);
            o.expiry = time + 7 days + 1;
            vm.expectRevert(Vault.BadExpiry.selector);
            this.bring(actions[i], hash, uint64(o.expiry), keys, o);
            o.expiry = i % 2 == 0 ? time : time + 7 days;
            bring(actions[i], hash, uint64(o.expiry), keys, o);
        }
        isCurrent(theirs, 2);
    }

    function test_new_guardians_take_over() public {
        payOn(vault, "a", recipient, BURST);
        propose(theirs);
        isPending(theirs, NOW, false);
        isCurrent(ours, 1);
        bytes32 hash = keccak256(theirs.groups);

        // Neither the old ones nor too few of the new ones can accept.
        Order memory acceptance = order(ACCEPT, hash);
        vm.expectRevert(Vault.WrongQuorum.selector);
        this.bring(ACCEPT, hash, soon(), ours, acceptance);
        bytes32 signed = digest(acceptance);
        Vault.Signers memory o = signers(theirs.operators, 3, signed);
        Vault.Signers memory c = signers(theirs.cosigners, 3, signed);
        vm.expectRevert(Vault.WrongQuorum.selector);
        vault.accept(soon(), signers(theirs.operators, 2, signed), c);
        vm.expectRevert(Vault.WrongQuorum.selector);
        vault.accept(soon(), o, signers(theirs.cosigners, 2, signed));
        vm.expectRevert(Vault.BadSignature.selector);
        vault.accept(soon(), signers(theirs.recovery, 3, signed), c);

        vm.warp(NOW + 1);
        vault.accept(uint64(NOW + 1 days), o, c);
        isCurrent(theirs, 2);
        nothingPending();
        // The bucket goes on as it was.
        require(vault.active() == NOW + 1 && vault.releasable() == 1000);
        vm.expectRevert(Vault.NothingPending.selector);
        vault.accept(uint64(NOW + 1 days), o, c);

        vm.warp(NOW + 1 days);
        vm.expectRevert(Vault.WrongQuorum.selector);
        this.release(ours, 1, "b");
        this.release(theirs, 2, "b");
    }

    function test_old_signatures_are_worth_nothing() public {
        // The same guardians again, so that only the number of the set tells them apart.
        propose(ours);
        accept(ours);
        isCurrent(ours, 2);
        bytes32 hash = keccak256(ours.groups);
        vm.deal(vault.depositAddress(hash), MINIMUM * UNIT);
        vm.expectRevert(Vault.BadSignature.selector);
        this.release(ours, 1, "b");
        for (uint256 action = SWEEP; action <= PROPOSE; ++action) {
            Order memory o = order(action, hash);
            o.set = 1;
            vm.expectRevert(Vault.BadSignature.selector);
            this.bring(action, hash, soon(), ours, o);
        }
        // An acceptance does not come back either when the same groups are proposed again.
        propose(ours);
        Order memory old = order(ACCEPT, hash);
        old.set = 2;
        vm.expectRevert(Vault.BadSignature.selector);
        this.bring(ACCEPT, hash, soon(), ours, old);
        accept(ours);
        vm.warp(NOW + 2 * QUIET);
        old = order(RECOVER, hash);
        old.set = 2;
        vm.expectRevert(Vault.BadSignature.selector);
        this.bring(RECOVER, hash, soon(), ours, old);
    }

    function test_a_later_proposal_replaces_the_first() public {
        propose(ours);
        vm.warp(NOW + 5);
        propose(theirs);
        isPending(theirs, NOW + 5, false);
        vm.expectRevert(Vault.WrongQuorum.selector);
        this.accept(ours);
        accept(theirs);
    }

    function test_a_proposal_needs_both_groups() public {
        bytes32 signed = digest(order(PROPOSE, keccak256(theirs.groups)));
        Vault.Signers memory o = signers(ours.operators, 5, signed);
        Vault.Signers memory c = signers(ours.cosigners, 2, signed);
        vm.expectRevert(Vault.WrongQuorum.selector);
        vault.propose(theirs.groups, soon(), signers(ours.operators, 4, signed), c);
        vm.expectRevert(Vault.WrongQuorum.selector);
        vault.propose(theirs.groups, soon(), o, signers(ours.cosigners, 1, signed));
        vm.expectRevert(Vault.BadSignature.selector);
        vault.propose(theirs.groups, soon(), signers(ours.recovery, 5, signed), c);
    }

    // Recovery.

    function test_a_recovery_after_quiet_and_delay() public {
        // A later release does not put it off.
        vm.warp(NOW + 1);
        payOn(vault, id, recipient, 1);
        require(vault.active() == NOW);
        vm.warp(NOW + QUIET - 1);
        vm.expectRevert(Vault.NotQuiet.selector);
        this.recover(theirs);
        vm.warp(NOW + QUIET);
        recover(theirs);
        isPending(theirs, NOW + QUIET, true);
        require(vault.active() == NOW);

        vm.warp(NOW + QUIET + DELAY - 1);
        vm.expectRevert(Vault.TooEarly.selector);
        this.accept(theirs);
        vm.warp(NOW + QUIET + DELAY);
        accept(theirs);
        isCurrent(theirs, 2);
        nothingPending();
        require(vault.active() == NOW + QUIET + DELAY);
        vm.expectRevert(Vault.NotQuiet.selector);
        this.recover(ours);
    }

    function test_only_recovery_holders_recover() public {
        vm.warp(NOW + QUIET);
        bytes32 signed = digest(order(RECOVER, keccak256(theirs.groups)));
        vm.expectRevert(Vault.WrongQuorum.selector);
        vault.recover(theirs.groups, soon(), signers(ours.recovery, 2, signed));
        vm.expectRevert(Vault.BadSignature.selector);
        vault.recover(theirs.groups, soon(), signers(ours.operators, 3, signed));
        vm.expectRevert(Vault.BadSignature.selector);
        vault.recover(theirs.groups, soon(), signers(ours.cosigners, 3, signed));
    }

    function test_any_sign_of_the_guardians_stops_a_recovery() public {
        for (uint256 i; i < 3; ++i) {
            uint256 time = block.timestamp + QUIET;
            vm.warp(time);
            recover(theirs);
            // Also at the last moment.
            vm.warp(time + DELAY);
            if (i == 0) {
                vm.deal(vault.depositAddress("commit"), MINIMUM * UNIT);
                sweep("commit");
            } else if (i == 1) {
                // Signatures work until they expire, also these.
                vm.deal(vault.depositAddress("other"), MINIMUM * UNIT);
                sweep("other");
            } else {
                propose(ours);
                isPending(ours, time + DELAY, false);
                require(vault.active() == time + DELAY);
                break;
            }
            require(vault.active() == time + DELAY);
            nothingPending();
            vm.expectRevert(Vault.NothingPending.selector);
            this.accept(theirs);
            vm.expectRevert(Vault.NotQuiet.selector);
            this.recover(theirs);
        }
        // This one is of the guardians, so it waits for nothing.
        accept(ours);
    }

    function test_a_release_leaves_a_recovery_in_place() public {
        vm.warp(NOW + QUIET);
        recover(theirs);
        vm.warp(NOW + QUIET + DELAY - 1);
        payOn(vault, "a", recipient, 1);
        require(vault.paid("a") && vault.active() == NOW);
        isPending(theirs, NOW + QUIET, true);
        vm.expectRevert(Vault.TooEarly.selector);
        this.accept(theirs);
        vm.warp(NOW + QUIET + DELAY);
        payOn(vault, "b", recipient, 1);
        accept(theirs);
        isCurrent(theirs, 2);
    }

    function test_a_refused_call_is_no_sign() public {
        vm.warp(NOW + QUIET);
        recover(theirs);
        vm.expectRevert(Vault.BelowMinimum.selector);
        this.sweep("commit");
        vm.expectRevert(Vault.NotYours.selector);
        vault.refund("inner", recipient);
        isPending(theirs, NOW + QUIET, true);
        require(vault.active() == NOW);
    }

    function test_a_sign_leaves_what_the_guardians_named() public {
        propose(theirs);
        vm.warp(NOW + 9);
        vm.deal(vault.depositAddress("commit"), MINIMUM * UNIT);
        sweep("commit");
        payOn(vault, "a", recipient, 1);
        isPending(theirs, NOW, false);
        accept(theirs);
    }

    function test_the_same_recovery_does_not_start_anew() public {
        vm.warp(NOW + QUIET);
        recover(theirs);
        vm.warp(NOW + QUIET + 1 hours);
        vm.expectRevert(Vault.AlreadyPending.selector);
        this.recover(theirs);
        // Another one does, and it also takes the place of what the guardians left behind.
        recover(ours);
        isPending(ours, NOW + QUIET + 1 hours, true);
        propose(theirs);
        vm.warp(NOW + 2 * QUIET + 1 hours);
        recover(theirs);
        isPending(theirs, NOW + 2 * QUIET + 1 hours, true);
        vm.expectRevert(Vault.TooEarly.selector);
        this.accept(theirs);
    }

    // Settings.

    function test_bad_settings_are_refused() public {
        Vault.Settings memory s = settings;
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
        s = settings;
        s.quiet = 0;
        bad(s);
        s = settings;
        s.delay = 0;
        bad(s);
    }

    function test_bad_groups_are_refused() public {
        // Quorums: half, more than there are, nobody at all.
        badGroups(small(1, 1, 1, address(1), address(2), address(3), address(4)));
        badGroups(small(2, 1, 2, address(1), address(2), address(3), address(4)));
        badGroups(small(0, 1, 2, address(1), address(2), address(3), address(4)));
        badGroups(abi.encodePacked(hex"010100010100", address(1), address(2)));
        // Order, and the same name or zero.
        badGroups(small(1, 1, 2, address(1), address(2), address(4), address(3)));
        badGroups(small(1, 1, 2, address(1), address(2), address(3), address(3)));
        badGroups(small(1, 1, 2, address(0), address(2), address(3), address(4)));
        // One name in two groups, for each two.
        badGroups(small(1, 1, 2, address(1), address(1), address(3), address(4)));
        badGroups(small(1, 1, 2, address(1), address(2), address(1), address(4)));
        badGroups(small(1, 1, 2, address(1), address(2), address(2), address(4)));
        // Lengths: every byte has to be of a name.
        bytes memory good = small(1, 1, 2, address(1), address(2), address(3), address(4));
        badGroups(bytes.concat(good, hex"00"));
        badGroups(bytes.concat(good, bytes20(address(5))));
        badGroups(abi.encodePacked(hex"010102010102", address(1), address(2), address(3)));
        badGroups("");
        badGroups(hex"0101010101");
        settings.groups = good;
        new Vault(settings);
    }

    // Helpers.

    function small(uint8 o, uint8 c, uint8 r, address a, address b, address x, address y)
        private
        pure
        returns (bytes memory)
    {
        return abi.encodePacked(o, c, r, hex"010102", a, b, x, y);
    }

    /// Neither the constructor nor the guardians nor the recovery holders can bring these.
    function badGroups(bytes memory encoded) private {
        Vault.Settings memory s = settings;
        s.groups = encoded;
        vm.expectRevert(Vault.BadGroups.selector);
        new Vault(s);
        Keys memory keys = ours;
        keys.groups = encoded;
        vm.expectRevert(Vault.BadGroups.selector);
        this.propose(keys);
        uint256 time = block.timestamp;
        vm.warp(time + QUIET);
        vm.expectRevert(Vault.BadGroups.selector);
        this.recover(keys);
        vm.warp(time);
    }

    /// A test is one transaction, and only the end of it frees the address of a contract that destroyed itself. This
    /// does the same. `gas.sh` sees the real thing on a node.
    function endTransaction(address at) private {
        require(at.code.length == 0);
        vm.resetNonce(at);
    }

    function bad(Vault.Settings memory s) private {
        vm.expectRevert(Vault.BadSettings.selector);
        new Vault(s);
    }

    function isCurrent(Keys memory keys, uint32 set) private view {
        require(keccak256(vault.groups()) == keccak256(keys.groups) && vault.guardianSet() == set);
    }

    function isPending(Keys memory keys, uint256 time, bool isRecovery) private view {
        (bytes memory groups, uint64 since, bool recovery) = vault.pending();
        require(keccak256(groups) == keccak256(keys.groups) && since == time && recovery == isRecovery);
    }

    function nothingPending() private view {
        (bytes memory groups, uint64 since, bool recovery) = vault.pending();
        require(groups.length == 0 && since == 0 && !recovery);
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
        Vault.Signers memory operators,
        Vault.Signers memory cosigners
    ) private {
        to.release(of_, who, amount, operators, cosigners);
    }

    function refused(Vault.Signers memory operators, Vault.Signers memory cosigners, bytes4 error) private {
        vm.expectRevert(error);
        send(vault, id, recipient, units, operators, cosigners);
    }

    /// Releases with fresh signatures of the first guardians.
    function payOn(Vault to, bytes32 of_, bytes32 who, uint256 amount) public {
        Order memory o = releaseOrder(of_, who, amount);
        o.vault = address(to);
        (Vault.Signers memory operators, Vault.Signers memory cosigners) = both(ours, o);
        send(to, of_, who, amount, operators, cosigners);
    }

    // Some of these are open so that a test can expect a refusal: the cheatcode takes the next call, which would be
    // one that only prepares.

    function release(Keys memory keys, uint256 set, bytes32 of_) external {
        Order memory o = releaseOrder(of_, recipient, 1);
        o.set = set;
        (Vault.Signers memory operators, Vault.Signers memory cosigners) = both(keys, o);
        send(vault, of_, recipient, 1, operators, cosigners);
    }

    function sweep(bytes32 commit) public {
        bring(SWEEP, commit, soon(), ours, order(SWEEP, commit));
    }

    /// The current guardians, `ours`, name the ones of `keys`.
    function propose(Keys memory keys) public {
        (Vault.Signers memory o, Vault.Signers memory c) = both(ours, order(PROPOSE, keccak256(keys.groups)));
        vault.propose(keys.groups, soon(), o, c);
    }

    function accept(Keys memory keys) public {
        bring(ACCEPT, 0, soon(), keys, order(ACCEPT, keccak256(keys.groups)));
    }

    function recover(Keys memory keys) public {
        bytes32 signed = digest(order(RECOVER, keccak256(keys.groups)));
        vault.recover(keys.groups, soon(), signers(ours.recovery, 3, signed));
    }

    function refusedOrder(uint256 action, Keys memory keys, Order memory signed) private {
        vm.expectRevert(Vault.BadSignature.selector);
        this.bring(action, keccak256(theirs.groups), soon(), keys, signed);
    }

    /// Calls the vault for `action` with the signatures of `keys` under `signed`. `commit` is only for a sweep, and
    /// the groups are those of `theirs`.
    function bring(uint256 action, bytes32 commit, uint64 expiry, Keys memory keys, Order memory signed) public {
        (Vault.Signers memory o, Vault.Signers memory c) = both(keys, signed);
        if (action == SWEEP) vault.sweep(commit, expiry, o, c);
        if (action == PROPOSE) vault.propose(theirs.groups, expiry, o, c);
        if (action == ACCEPT) vault.accept(expiry, o, c);
        if (action == RECOVER) {
            vault.recover(theirs.groups, expiry, signers(keys.recovery, keys.quorums[2], digest(signed)));
        }
    }

    /// The signatures of the vectors for the guardians that `bitmap` names.
    function vectors(bool isOperators, uint256 bitmap) private view returns (Vault.Signers memory group) {
        group.bitmap = bitmap;
        bytes[] storage all = isOperators ? operatorSignatures : cosignerSignatures;
        for (uint256 i; i < all.length; ++i) {
            if (bitmap >> i & 1 == 1) group.signatures = bytes.concat(group.signatures, all[i]);
        }
    }

    /// The signatures of the vectors under one order, which are of the first of a group.
    function taken(string memory name, string memory group) private view returns (Vault.Signers memory signed) {
        bytes[] memory all = list(string.concat(name, ".", group, "_signatures"));
        signed.bitmap = (1 << all.length) - 1;
        for (uint256 i; i < all.length; ++i) {
            signed.signatures = bytes.concat(signed.signatures, all[i]);
        }
    }

    function both(Keys memory keys, Order memory o)
        private
        pure
        returns (Vault.Signers memory operators, Vault.Signers memory cosigners)
    {
        bytes32 signed = digest(o);
        operators = signers(keys.operators, keys.quorums[0], signed);
        cosigners = signers(keys.cosigners, keys.quorums[1], signed);
    }

    /// Signatures of the first `count` of a group.
    function signers(uint256[] memory keys, uint256 count, bytes32 signed)
        private
        pure
        returns (Vault.Signers memory group)
    {
        group.bitmap = (1 << count) - 1;
        for (uint256 i; i < count; ++i) {
            group.signatures = bytes.concat(group.signatures, sign(keys[i], signed));
        }
    }

    function sign(uint256 key, bytes32 signed) private pure returns (bytes memory) {
        (uint8 v, bytes32 r, bytes32 s) = vm.sign(key, signed);
        return abi.encodePacked(r, s, v);
    }

    /// Signatures `from` to `to` of a list.
    function slice(bytes memory all, uint256 from, uint256 to) private pure returns (bytes memory out) {
        out = new bytes((to - from) * 65);
        for (uint256 i; i < out.length; ++i) {
            out[i] = all[from * 65 + i];
        }
    }

    function soon() private view returns (uint64) {
        return uint64(block.timestamp + 1 days);
    }

    function order(uint256 action, bytes32 of_) private view returns (Order memory o) {
        o.action = action;
        o.sourceNetwork = bytes32(block.chainid);
        o.emitter = bytes32(uint256(uint160(address(vault))));
        o.id = of_;
        o.network = block.chainid;
        o.vault = address(vault);
        o.set = vault.guardianSet() + (action == ACCEPT ? 1 : 0);
        o.expiry = soon();
    }

    function releaseOrder(bytes32 of_, bytes32 who, uint256 amount) private view returns (Order memory o) {
        o = order(RELEASE, of_);
        o.sourceNetwork = settings.stellar;
        o.emitter = settings.gateway;
        o.units = amount;
        o.recipient = abi.encode(who);
        o.expiry = type(uint64).max;
    }

    function digest(Order memory o) private pure returns (bytes32) {
        bytes memory sourceType = "SourceEvent(bytes32 network,bytes32 emitter,bytes32 id,uint32 index)";
        bytes32 source = keccak256(abi.encode(keccak256(sourceType), o.sourceNetwork, o.emitter, o.id, o.index));
        bytes32 asset = keccak256(abi.encode(keccak256("Asset(bytes32 network,bytes token)"), o.network, keccak256("")));
        bytes32 transferType = keccak256(
            bytes.concat(
                "TransferAttestation(uint8 action,SourceEvent source,bytes32 destinationNetwork,"
                "bytes32 destinationContract,bytes32 asset,uint256 amount,bytes recipient,uint32 guardianSet,uint64 expiry)",
                sourceType
            )
        );
        bytes memory head = abi.encode(transferType, o.action, source, o.network, o.vault);
        bytes memory tail = abi.encode(asset, o.units, keccak256(o.recipient), o.set, o.expiry);
        bytes32 domain = keccak256(
            abi.encode(keccak256("EIP712Domain(string name,string version)"), keccak256("toketoke"), keccak256("1"))
        );
        return keccak256(abi.encodePacked(hex"1901", domain, keccak256(bytes.concat(head, tail))));
    }

    function readKeys(Keys storage keys, string memory at, uint256 o, uint256 c, uint256 r) private {
        keys.operators = secrets(string.concat(at, ".operators["), o);
        keys.cosigners = secrets(string.concat(at, ".cosigners["), c);
        keys.recovery = secrets(string.concat(at, ".recovery["), r);
        keys.quorums[0] = vm.parseJsonUint(json, string.concat(at, ".operator_quorum"));
        keys.quorums[1] = vm.parseJsonUint(json, string.concat(at, ".cosigner_quorum"));
        keys.quorums[2] = vm.parseJsonUint(json, string.concat(at, ".recovery_quorum"));
        keys.groups = vm.parseBytes(string.concat("0x", vm.parseJsonString(json, string.concat(at, ".groups"))));
    }

    function secrets(string memory at, uint256 count) private view returns (uint256[] memory keys) {
        keys = new uint256[](count);
        for (uint256 i; i < count; ++i) {
            keys[i] = word(string.concat(at, vm.toString(i), "].key"));
        }
    }

    function list(string memory path) private view returns (bytes[] memory all) {
        string[] memory words = vm.parseJsonStringArray(json, path);
        all = new bytes[](words.length);
        for (uint256 i; i < words.length; ++i) {
            all[i] = vm.parseBytes(string.concat("0x", words[i]));
        }
    }

    function word(string memory path) private view returns (uint256) {
        return vm.parseUint(string.concat("0x", vm.parseJsonString(json, path)));
    }
}
