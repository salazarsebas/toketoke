# 0012. One small server

**Context.** The server carries messages. It holds no key that can move the reserve.

**Decision.** One program runs the API and the worker in one process and also serves the website's files. Guardians call it and it calls no guardian.

**What else was possible.** API and worker as two services with separate database rights, so that the part facing the internet holds nothing worth stealing. A separate static host for the website.

**What it costs us.** A flaw in the API reaches the worker's relayer account and fee wallet. One outage takes down website and API together. While the server is down, transfers wait. A withdrawal can still be requested and cancelled directly on Stellar.

**What would change our mind.** Real value in the fee wallet, or a second copy of the server. Splitting into two services is the next step.
