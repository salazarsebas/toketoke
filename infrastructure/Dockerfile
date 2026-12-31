# syntax=docker/dockerfile:1
# One image with the server, the guardian program and the website.
#
#   docker build -f infrastructure/Dockerfile -t toketoke .
#
# Every base image is pinned by digest. For the same layers twice, build with
# SOURCE_DATE_EPOCH set to the time of the commit and --output rewrite-timestamp=true,
# as ci/image.sh does.

FROM oven/bun:1.5.0-slim@sha256:87bb0c95059d336a4f0eeb75385e4035a6027e7323ac0d91587c2fa83e44123d AS web
WORKDIR /src
# Manifests first, so that the dependencies are only installed again when they change.
COPY package.json bun.lock bunfig.toml ./
COPY apps/web/package.json apps/web/
COPY packages/sdk/package.json packages/sdk/
COPY examples/package.json examples/
COPY tests/package.json tests/
COPY tools/deploy/package.json tools/deploy/
COPY tools/diagrams/package.json tools/diagrams/
RUN bun install --frozen-lockfile --filter @toketoke/web
COPY apps/web apps/web
COPY packages/sdk packages/sdk
# The developer pages are written from the API description and the examples.
COPY examples examples
COPY docs/api docs/api
# Public contract addresses, which the website has built in.
COPY deployments deployments
# The address the website is served from, for its sitemap and canonical links.
ARG SITE_URL=http://localhost:8080
# Content of another deployment file, for a bridge that is not the one in deployments/testnet.json.
ARG DEPLOYMENT_JSON
ARG PUBLIC_RPC
ARG PUBLIC_HORIZON
RUN cd apps/web && bun run build

FROM rust:1.100.1-slim-bookworm@sha256:47145dcd375f5f2a29b245a79009b5a341c6001cf42e9bff5f5e5ab9f4abf16a AS rust
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY .cargo .cargo
COPY crates crates
COPY apps/server apps/server
# The registry and the compiled dependencies stay between builds in cache mounts.
# What leaves this stage has to be copied out of them.
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cargo-target,target=/src/target \
    cargo build --release --locked -p toketoke-server -p toketoke-guardian \
    && install -D -t /out target/release/toketoke-server target/release/toketoke-guardian

# Only for the health check: the runtime image has no shell and no HTTP client.
FROM busybox:1.37.0-musl@sha256:ab3c17bffe320906cb217e1ef8d840a2c188a4a133b53216f6f10acb6360981d AS busybox

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
COPY --from=busybox /bin/busybox /bin/busybox
COPY --from=rust /out/ /usr/local/bin/
COPY --from=web /src/apps/web/dist /srv/web
# Public addresses, from which the server takes the names of the guardians.
COPY --from=web /src/deployments /srv/deployments
# Used where keys arrive as variables instead of files.
COPY --chmod=755 infrastructure/guardians.sh /usr/local/bin/guardians
ENV WEB_DIR=/srv/web DEPLOYMENT_FILE=/srv/deployments/testnet.json PORT=8080
USER 65532:65532
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s --retries=3 \
  CMD ["/bin/busybox", "sh", "-c", "/bin/busybox wget -q -O /dev/null \"http://127.0.0.1:$PORT/healthz\""]
ENTRYPOINT ["/usr/local/bin/toketoke-server"]
