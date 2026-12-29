# The platform's units, built from the one Cargo workspace: `docker build --target <unit> .`.
# Compose builds every unit from here; the build stage is shared, and its caches persist between
# builds so a change recompiles only what it touches. Every unit is built in one cargo build, each
# with `link`'s TLS: the units reach each other, PostgreSQL and OpenBao over TLS, trusting only the
# installation's authority.
# The local run's test model provider, `model`, its test issuer, `issuer`, and the tool that makes
# an installation's keys, `keys`, have stages of their own that no unit's image builds.
# So has the stand-in for a connector's external system, `standin`, and `listening`, which every
# image but the key maker's and sandbox's holds for its health check.
# Every worktree shares the machine's one BuildKit, so the cargo target cache is named by the build
# argument AIKUORA_CARGO_TARGET, which Compose sets per worktree: a build never reuses artifacts another
# worktree compiled from other sources. The registry cache, which holds only downloaded crates, stays
# shared.

FROM rust:1.100.1-slim-trixie AS source
# The C library sandbox filters system calls with, which it links dynamically; before the code, so a
# change to it never installs this again.
RUN apt-get update \
    && apt-get install --yes --no-install-recommends libseccomp-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .

FROM source AS build
ARG AIKUORA_CARGO_TARGET=engine-cargo-target
RUN --mount=type=cache,id=engine-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${AIKUORA_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p conductor -p egress -p sandbox -p vault \
    && mkdir -p /out \
    && cp target/release/conductor target/release/vault target/release/egress \
      target/release/sandbox /out/

# What tells whether a program answers on its ports, for the health checks, since the images have no
# shell to ask with: built in a cargo build of its own.
FROM source AS listening-build
ARG AIKUORA_CARGO_TARGET=engine-cargo-target
RUN --mount=type=cache,id=engine-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${AIKUORA_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p listening \
    && mkdir -p /out \
    && cp target/release/listening /out/

# Debian 13's C library, and no shell, package manager or other program an intruder could use. Its
# tag moves with Debian's updates, so it is fixed by its digest, the one that joins every
# processor's image.
FROM gcr.io/distroless/cc-debian13@sha256:d3060f1f46d2e4b2e11b5dfc1244df4402ec9f3e3cc2ecca5eae6bd1ee76890a AS distroless

# It brings the public certificate authorities, emptied here: the PostgreSQL client of conductor and
# vault trusts the system's beside the installation's own, so with them a certificate a public
# authority signed would pass for the database's.
FROM distroless AS minimal
COPY <<EOF /etc/ssl/certs/ca-certificates.crt
EOF

# Every unit but sandbox runs as an unprivileged user, with nothing but its binary, `listening` and
# what it reaches with.
FROM minimal AS runtime
COPY --from=listening-build /out/listening /usr/local/bin/listening
USER 10001:10001

FROM runtime AS conductor
COPY --from=build /out/conductor /usr/local/bin/conductor
ENTRYPOINT ["conductor"]
CMD ["serve"]

FROM runtime AS vault
COPY --from=build /out/vault /usr/local/bin/vault
ENTRYPOINT ["vault"]
CMD ["serve"]

# egress reaches model providers over TLS, verified against the public certificate authorities, so
# its image alone carries them.
FROM runtime AS egress
COPY --from=distroless /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build /out/egress /usr/local/bin/egress
ENTRYPOINT ["egress"]

# The test model provider, for the local run and the tests only: built in a cargo build of its own,
# so it shares no features with a unit, and copied into no unit's image.
FROM source AS model-build
ARG AIKUORA_CARGO_TARGET=engine-cargo-target
RUN --mount=type=cache,id=engine-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${AIKUORA_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p test-model \
    && mkdir -p /out \
    && cp target/release/model /out/

# Its provider port and its control port.
FROM runtime AS model
COPY --from=model-build /out/model /usr/local/bin/model
EXPOSE 8080 8081
ENTRYPOINT ["model"]

# The test issuer, which stands in for the team issuer, for the local run and the tests only: built
# in a cargo build of its own, so it shares no features with a unit, and copied into no unit's
# image.
FROM source AS issuer-build
ARG AIKUORA_CARGO_TARGET=engine-cargo-target
RUN --mount=type=cache,id=engine-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${AIKUORA_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p test-issuer \
    && mkdir -p /out \
    && cp target/release/issuer /out/

# Its provider port and its control port.
FROM runtime AS issuer
COPY --from=issuer-build /out/issuer /usr/local/bin/issuer
EXPOSE 8080 8081
ENTRYPOINT ["issuer"]

# The stand-in for a connector's external system, for a run on one machine only: built in a cargo
# build of its own, so it shares no features with a unit, and copied into no unit's image.
FROM source AS standin-build
ARG AIKUORA_CARGO_TARGET=engine-cargo-target
RUN --mount=type=cache,id=engine-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${AIKUORA_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p standin \
    && mkdir -p /out \
    && cp target/release/standin /out/

# Its provider port and its control port.
FROM runtime AS standin
COPY --from=standin-build /out/standin /usr/local/bin/standin
EXPOSE 8080 8081
ENTRYPOINT ["standin"]

# The tool that makes an installation's keys (the service keys, the key of platform tokens, the
# authority, its servers' certificates, conductor's request keys and the engine's own key), for a
# run on one machine only: built in a cargo build of its own, and copied into no unit's image. It
# writes into the folder mounted at `/keys`, as the user who runs it.
FROM source AS keys-build
ARG AIKUORA_CARGO_TARGET=engine-cargo-target
RUN --mount=type=cache,id=engine-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${AIKUORA_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p keys \
    && mkdir -p /out \
    && cp target/release/keys /out/

FROM minimal AS keys
COPY --from=keys-build /out/keys /usr/local/bin/keys
ENTRYPOINT ["keys", "/keys"]

# sandbox's builds compile a bundle with ComponentizeJS on Node: the compiler is a pnpm workspace
# of its own, so its dependencies come from its own lockfile, with no other package's manifest, and
# a change to the repository's other packages never installs them again.
FROM node:26.15.0-trixie-slim AS compiler
WORKDIR /src/services/sandbox/compiler
RUN npm install --global --no-fund --no-audit pnpm@12.29.0
COPY services/sandbox/compiler/package.json services/sandbox/compiler/pnpm-lock.yaml \
    services/sandbox/compiler/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile --prod
COPY services/sandbox/compiler/compile.mjs ./
# ComponentizeJS brings an engine for each way to compile, and a build uses the plain one.
RUN cd node_modules/@bytecodealliance/componentize-js/lib \
    && rm -r nightmonkey starlingmonkey_embedding.debug.wasm starlingmonkey_embedding_nightmonkey.wasm \
      starlingmonkey_embedding_weval.wasm starlingmonkey_ics.wevalcache
# What is left must compile a bundle, or the image is not built.
COPY contracts/external/tool.wit services/sandbox/compiler/proof/project.js /proof/
RUN cd /proof && node /src/services/sandbox/compiler/compile.mjs /proof/tool.wit /proof \
    && test -s project.wasm

# The component that runs agents' scripts: CPython with `runner.py`, built by componentize-py from
# the packages `requirements.txt` pins by hash. Only the component ships, with the notice of each
# part it holds.
FROM python:3.14.11-slim-trixie AS script
RUN pip install --no-cache-dir --root-user-action ignore uv==0.13.14
COPY services/sandbox/script /src
RUN UV_NO_CACHE=1 sh /src/build.sh /out \
    && cp -R /src/notices /out/ \
    && test -s /out/notices/cpython.rst

# The main process runs as root, with only the capabilities Compose leaves it, and starts each
# project's process under a user of its own, to whom it gives the project's folder of kept compiled
# components and a home, where the build's Node keeps the Wasmtime cache of ComponentizeJS's own
# engine. Both folders live as long as the container, since the key that tags kept components is
# drawn anew at each start; only root lists them, and only root reaches `keys`, where sandbox's key
# to conductor is mounted.
# It is Debian with Node alone, without npm. It keeps Debian's shell, which kills whatever a build
# leaves running. libseccomp is Debian's own package, with its license file, LGPL-2.1: `sandbox` must
# find it there, never hold a copy of it, or the image is not built.
FROM debian:trixie-slim AS sandbox
COPY --from=compiler /usr/local/bin/node /usr/local/bin/node
RUN apt-get update \
    && apt-get install --yes --no-install-recommends libatomic1 libseccomp2 libstdc++6 \
    && rm -rf /var/lib/apt/lists/* \
    && node --version
RUN install --directory --mode 0711 /var/lib/aikuora/compiled /var/lib/aikuora/homes \
    && install --directory --mode 0700 /var/lib/aikuora/keys
COPY --from=compiler /src /opt/aikuora
COPY contracts/external/tool.wit /opt/aikuora/tool.wit
COPY --from=script /out /opt/aikuora/script
COPY --from=build /out/sandbox /usr/local/bin/sandbox
RUN ldd /usr/local/bin/sandbox | grep --quiet "libseccomp.so.2 => /" \
    && test -s /usr/share/doc/libseccomp2/copyright
ENV AIKUORA_SANDBOX_NODE=/usr/local/bin/node \
    AIKUORA_SANDBOX_COMPILER=/opt/aikuora/services/sandbox/compiler/compile.mjs \
    AIKUORA_SANDBOX_WIT=/opt/aikuora/tool.wit \
    AIKUORA_SANDBOX_SCRIPT=/opt/aikuora/script/script.wasm \
    AIKUORA_SANDBOX_COMPILED=/var/lib/aikuora/compiled \
    AIKUORA_SANDBOX_HOMES=/var/lib/aikuora/homes
ENTRYPOINT ["sandbox"]

# sandbox with the program that attacks the walls around a project's process, for the tests only:
# built in a cargo build of its own, and never published.
FROM source AS attacks-build
ARG AIKUORA_CARGO_TARGET=engine-cargo-target
RUN --mount=type=cache,id=engine-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=${AIKUORA_CARGO_TARGET},target=/src/target,sharing=locked \
    cargo build --release --locked -p attacks \
    && mkdir -p /out \
    && cp target/release/attacks /out/

FROM sandbox AS attacks
COPY --from=attacks-build /out/attacks /usr/local/bin/attacks
