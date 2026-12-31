// The lab has no faucet: its own miner wallet pays a deposit. The commands run
// in the container of infrastructure/compose.yml that already knows the password.

/** Blocks mined by the second command, more than a deposit waits for. */
const BLOCKS = 6;

const cli = (command: string) =>
  `docker exec toketoke-lab-miner-1 sh -c 'bitcoin-cli -regtest -rpcconnect=bitcoind -rpcuser=lab -rpcpassword="$RPC_PASSWORD" -rpcwallet=miner ${command}'`;

export const labCommands = (address: string, btc: string) => ({
  pay: cli(`sendtoaddress ${address} ${btc}`),
  mine: cli(`-generate ${BLOCKS}`),
});
