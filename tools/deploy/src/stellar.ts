/** Reading, simulating, sending: the little a deployment needs from a Stellar RPC. */
import {
  Account,
  Address,
  Asset,
  Contract,
  hash,
  Keypair,
  Operation,
  rpc,
  SorobanDataBuilder,
  StrKey,
  type Transaction,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";

export interface Network {
  rpcUrl: string;
  passphrase: string;
  friendbotUrl: string;
}

const INCLUSION_FEE = "10000";
const TIMEOUT_SECONDS = 90;
/** How often a transaction is made anew after its time ran out. */
const TRANSACTIONS = 3;
/** Looks for a transaction before it is sent again. */
const LOOKS = 5;
const BUSY_ATTEMPTS = 20;
/** What a public RPC server says when it wants the question again later. */
const BUSY =
  /queue full|retry later|429|502|503|TRY_AGAIN_LATER|socket|timed? ?out/i;

/** The RPC client throws what the server answered, which is not an Error. */
const said = (error: unknown) =>
  `${String(error)} ${(error as { message?: string }).message ?? ""}`;

/** Only for requests that change nothing, or that may safely be sent twice. */
async function patient<T>(request: () => Promise<T>): Promise<T> {
  for (let attempt = 1; ; attempt++) {
    try {
      return await request();
    } catch (error) {
      if (attempt === BUSY_ATTEMPTS || !BUSY.test(said(error))) throw error;
      await Bun.sleep(Math.min(attempt * 2000, 10_000));
    }
  }
}

export class Chain {
  readonly server: rpc.Server;

  constructor(
    readonly network: Network,
    /** Milliseconds between two looks for a transaction. */
    private readonly pause = 1000,
  ) {
    this.server = new rpc.Server(network.rpcUrl, {
      allowHttp: network.rpcUrl.startsWith("http://"),
    });
  }

  private async entry(key: xdr.LedgerKey) {
    return (await patient(() => this.server.getLedgerEntries(key))).entries[0];
  }

  /** The account as the ledger holds it, or nothing. */
  async account(id: string): Promise<xdr.AccountEntry | undefined> {
    const key = xdr.LedgerKey.account(
      new xdr.LedgerKeyAccount({
        accountId: Keypair.fromPublicKey(id).xdrAccountId(),
      }),
    );
    const data = (await this.entry(key))?.val;
    return data?.type === "account" ? data.account : undefined;
  }

  async fund(id: string): Promise<boolean> {
    if (await this.account(id)) return false;
    for (let attempt = 1; ; attempt++) {
      const url = `${this.network.friendbotUrl}?addr=${id}`;
      const response = await fetch(url, {
        signal: AbortSignal.timeout(60_000),
      }).catch(() => null);
      // A request whose answer was lost may have funded the account.
      for (let wait = 0; wait < 5; wait++) {
        if (await this.account(id)) return true;
        await Bun.sleep(1000);
      }
      if (attempt === 5)
        throw new Error(`friendbot did not fund ${id}: ${response?.status}`);
    }
  }

  async trusts(account: string, asset: Asset): Promise<boolean> {
    const key = xdr.LedgerKey.trustline(
      new xdr.LedgerKeyTrustLine({
        accountId: Keypair.fromPublicKey(account).xdrAccountId(),
        asset: asset.toTrustLineXDRObject(),
      }),
    );
    return (await this.entry(key)) !== undefined;
  }

  async hasCode(wasmHash: Buffer): Promise<boolean> {
    const key = xdr.LedgerKey.contractCode(
      new xdr.LedgerKeyContractCode({ hash: wasmHash }),
    );
    return (await this.entry(key)) !== undefined;
  }

  /** The hash of the code a contract runs, "asset" for an asset contract, or nothing. */
  async contractCode(id: string): Promise<string | undefined> {
    const found = await this.entry(new Contract(id).getFootprint());
    if (!found) return undefined;
    const data = found.val;
    if (
      data.type !== "contractData" ||
      data.contractData.val.type !== "scvContractInstance"
    ) {
      throw new Error(`${id} is not a contract`);
    }
    const { executable } = data.contractData.val.instance;
    return executable.type === "contractExecutableWasm"
      ? Buffer.from(executable.wasmHash.toXdr()).toString("hex")
      : "asset";
  }

  /** Signs, sends and waits. Returns the transaction hash. */
  async send(
    label: string,
    operations: xdr.Operation | xdr.Operation[],
    signers: Keypair[],
    footprint?: xdr.LedgerKey[],
    /** An account with several signers. Without one, the first signer is the source. */
    from?: string,
  ): Promise<string> {
    for (let made = 1; ; made++) {
      const tx = await this.signed(operations, signers, footprint, from);
      const { hash, status } = await this.settle(label, tx);
      if (status === rpc.Api.GetTransactionStatus.SUCCESS) {
        console.log(`${label}: ${hash}`);
        return hash;
      }
      // One that is not in a block when its time is over never will be, so a new one cannot do the same twice.
      if (
        status === rpc.Api.GetTransactionStatus.FAILED ||
        made === TRANSACTIONS
      )
        throw new Error(`${label}: ${status} ${hash}`);
    }
  }

  private async signed(
    operations: xdr.Operation | xdr.Operation[],
    signers: Keypair[],
    footprint?: xdr.LedgerKey[],
    from?: string,
  ): Promise<Transaction> {
    const list = [operations].flat();
    const account = await this.server.getAccount(
      from ?? signers[0]!.publicKey(),
    );
    const builder = new TransactionBuilder(account, {
      fee: INCLUSION_FEE,
      networkPassphrase: this.network.passphrase,
    }).setTimeout(TIMEOUT_SECONDS);
    for (const operation of list) builder.addOperation(operation);
    if (footprint) {
      builder.setSorobanData(
        new SorobanDataBuilder().setReadOnly(footprint).build(),
      );
    }
    let tx = builder.build();
    const soroban = ["invokeHostFunction", "extendFootprintTtl"];
    if (soroban.includes(list[0]!.body.type)) {
      const unprepared = tx;
      tx = await patient(() => this.server.prepareTransaction(unprepared));
    }
    tx.sign(...signers);
    return tx;
  }

  /** Sends until the transaction is in a block, or the ledger's time shows that it never will be. */
  private async settle(label: string, tx: Transaction) {
    const until = Number(tx.timeBounds!.maxTime);
    const hash = Buffer.from(tx.hash()).toString("hex");
    // Once the answer to a send got lost, a ledger may have the transaction, whatever the next send is told.
    let lost = false;
    let refusal: Error | undefined;
    try {
      const sent = await patient(async () => {
        const reply = await this.server.sendTransaction(tx).catch((error) => {
          lost = true;
          throw error;
        });
        if (reply.status === "TRY_AGAIN_LATER") throw new Error(reply.status);
        return reply;
      });
      if (sent.status === "ERROR")
        refusal = new Error(`${label}: ${sent.errorResult?.result.type}`);
    } catch (error) {
      refusal = error instanceof Error ? error : new Error(said(error));
    }
    if (refusal && !lost) throw refusal;
    for (let look = 1; ; look++) {
      await Bun.sleep(this.pause);
      const { status, latestLedgerCloseTime } = await patient(() =>
        this.server.getTransaction(hash),
      );
      if (status !== rpc.Api.GetTransactionStatus.NOT_FOUND)
        return { hash, status };
      if (Number(latestLedgerCloseTime) > until) {
        if (refusal) throw refusal;
        return { hash, status };
      }
      // The server may lag behind the network, so our clock can end the wait but proves nothing.
      if (Date.now() / 1000 > until + 60)
        throw new Error(
          `${label}: the outcome of ${hash} is unknown. Look it up before you run this again.`,
        );
      // A node drops what has waited for four ledgers. The same signed bytes count once, however often they are sent.
      if (look % LOOKS === 0)
        await this.server.sendTransaction(tx).catch(() => undefined);
    }
  }

  /** What a contract keeps in its instance under an enum key such as `Config`. */
  async stored(
    contract: string,
    variant: string,
    ...fields: xdr.ScVal[]
  ): Promise<xdr.ScVal> {
    const data = (await this.entry(new Contract(contract).getFootprint()))?.val;
    if (
      data?.type !== "contractData" ||
      data.contractData.val.type !== "scvContractInstance"
    ) {
      throw new Error(`${contract} is not a contract`);
    }
    const key = xdr.ScVal.scvVec([
      xdr.ScVal.scvSymbol(variant),
      ...fields,
    ]).toXdr("base64");
    const storage = data.contractData.val.instance.storage ?? [];
    const found = storage.find((item) => item.key.toXdr("base64") === key);
    if (!found) throw new Error(`${contract} has no ${variant}`);
    return found.val;
  }

  /** The two ledger entries that keep a contract callable. */
  codeAndInstance(contract: string, wasmHash: Buffer): xdr.LedgerKey[] {
    return [
      xdr.LedgerKey.contractCode(
        new xdr.LedgerKeyContractCode({ hash: wasmHash }),
      ),
      new Contract(contract).getFootprint(),
    ];
  }

  /** Calls a function without sending anything. */
  async read(
    contract: string,
    fn: string,
    ...args: xdr.ScVal[]
  ): Promise<xdr.ScVal> {
    const source = new Account(Keypair.random().publicKey(), "0");
    const tx = new TransactionBuilder(source, {
      fee: INCLUSION_FEE,
      networkPassphrase: this.network.passphrase,
    })
      .addOperation(new Contract(contract).call(fn, ...args))
      .setTimeout(TIMEOUT_SECONDS)
      .build();
    const result = await patient(async () => {
      const found = await this.server.simulateTransaction(tx);
      if ("error" in found && BUSY.test(found.error))
        throw new Error(found.error);
      return found;
    });
    if (!rpc.Api.isSimulationSuccess(result)) {
      throw new Error(
        `${fn}: ${"error" in result ? result.error : "no result"}`,
      );
    }
    return result.result!.retval;
  }

  /** The address a contract created by `deployer` with `salt` will have. */
  contractId(deployer: string, salt: Buffer): string {
    const preimage = xdr.HashIdPreimage.envelopeTypeContractId(
      new xdr.HashIdPreimageContractId({
        networkId: hash(Buffer.from(this.network.passphrase)),
        contractIdPreimage:
          xdr.ContractIdPreimage.contractIdPreimageFromAddress(
            new xdr.ContractIdPreimageFromAddress({
              address: new Address(deployer).toScAddress(),
              salt,
            }),
          ),
      }),
    );
    return StrKey.encodeContract(hash(preimage.toXdr()));
  }

  createContract(
    deployer: string,
    wasmHash: Buffer,
    salt: Buffer,
    args: xdr.ScVal[],
  ) {
    return Operation.createCustomContract({
      address: new Address(deployer),
      wasmHash,
      salt,
      constructorArgs: args,
    });
  }
}
