# 0011. PostgreSQL and no cache

**Context.** The server keeps transfers, their history and its jobs. It must not lose an acknowledged write.

**Decision.** PostgreSQL holds everything, including the job queue (`SKIP LOCKED`). No Redis and no separate queue service.

**What else was possible.** SQLite, which saves a service. A queue or workflow service. A cache.

**Numbers** (local, one machine). PostgreSQL with a small configuration idled at 15 MB and lost none of 41,389 acknowledged writes in five crashes. With `synchronous_commit` off it lost 1,286. At 300 requests a second the median request took 279 microseconds without a cache, 164 with one inside the process and 672 with Redis ([E81, E82, E87](../experiments/README.md)).

**What it costs us.** A second service to run and back up.

**What would change our mind.** Several copies of the API that must share rate limits, or a load where the database is the limit.
