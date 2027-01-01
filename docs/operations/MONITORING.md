# Monitoring

What there is to watch in the testnet release. No alerting service is set up:
somebody has to look, or point an uptime checker at the two addresses below.

## Signals that exist

| Signal | Where | Alarm when | What it means |
| --- | --- | --- | --- |
| `GET /healthz` | server | not 200 | The process is gone. Docker marks the container unhealthy |
| `GET /readyz` | server | 503 | The database does not answer. Railway holds back a release on it |
| `GET /v1/status`, `status` | server | `degraded` for 15 minutes, or `down` | A chain could not be read, or a direction is not open |
| `GET /v1/status`, `chains[].observed_at` | server | older than a few minutes | The worker does not turn, or that chain's source is down |
| `GET /v1/status`, `chains[].light_client_height` | server | far below the Bitcoin height | Headers are not relayed: worker, relayer balance or source |
| `GET /v1/status`, `directions[].status` | server | `stopped` | A watcher stopped this direction. `stopped_by` and `since` say who and when. Find out why before resuming |
| `GET /v1/reserves`, `data[].status` | server | `short` | Bitcoin holds less than what is issued and owed. Stop both directions. `unknown` only says that the comparison is old |
| Server log, `"level":"ERROR"` | server | any | A request failed or the job queue cannot be read |
| Server log, `the fee wallet needs funds` | server | still there after a block | Payouts and sweeps cannot pay the miner. The line says how much is missing |
| Server log, `job failed`, `credit refused`, `approval refused`, `payout step failed` | server | the same line again and again | One transfer is stuck. The line names it |
| Guardian log, `refused: ...` | guardians | on a transfer that should pass | The guardian sees something else than the server claims. Take it seriously |
| Issue `A network we use has changed` | GitHub, from the workflow `networks` | open | A network we use has new rules, or announced some. Read the table, adapt what has to be, then record it with `bun tools/watch/src/cli.ts --write` |
| Workflow `networks` fails | GitHub | two days in a row | A network could not be read, so a change there would go unseen |
| Container restarts | Docker or Railway | more than a few | Read the log before the next restart |
| Memory of each service | Railway | near its limit (server and guardians 96 MB, relay 128, PostgreSQL 256) | The next step is a kill |
| Usage of the project | Railway | more than 1.20 USD in a week | The month will pass the included 5 USD |

## Limits on Railway

The workspace has a hard limit of 25 USD a month. Reaching it stops every service
of the workspace, those of other projects too. 10 USD is the lowest that Railway
accepts.

## Not watched

The balance of the relayer, the age of backups, and the XLM
spent on contract storage have no alarm. Look at them by hand.
