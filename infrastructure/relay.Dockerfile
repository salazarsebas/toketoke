# syntax=docker/dockerfile:1
# The relay that proves locks of XLM on Thruput, as one program.
#
#   docker build -f infrastructure/relay.Dockerfile -t toketoke-relay .
#
# Apart from the image of the server, because nothing of it is needed here. Every base image is pinned by digest.

FROM oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d AS build
WORKDIR /src
COPY package.json bun.lock bunfig.toml ./
COPY thruput/relay/package.json thruput/relay/
COPY thruput/builder/package.json thruput/builder/
RUN bun install --frozen-lockfile --production --filter @toketoke/thruput-relay
COPY thruput/relay/src thruput/relay/src
COPY thruput/builder/src thruput/builder/src
# A small heap that is collected more often: memory is what the host bills.
RUN bun build --compile --compile-exec-argv="--smol" --outfile /out/toketoke-relay thruput/relay/src/cli.ts

FROM busybox:1.37.0-musl@sha256:ab3c17bffe320906cb217e1ef8d840a2c188a4a133b53216f6f10acb6360981d AS busybox

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
COPY --from=busybox /bin/busybox /bin/busybox
COPY --from=build /out/ /usr/local/bin/
# Public addresses, among them the bridge on Thruput.
COPY deployments /srv/deployments
COPY --chmod=755 infrastructure/relay.sh /usr/local/bin/relay
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/relay"]
