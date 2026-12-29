# syntax=docker/dockerfile:1
# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
#
# The ROME VI dedicated server as a container image (Linux, x86-64). Build from the repository's
# root:
#
#   docker build -f deploy/server.Dockerfile -t romevi-server .
#
# The first stage builds the static (musl) server exactly as the release workflow's Linux job
# does, and packages it with scripts/Package-Server.ps1, so the image holds what the Linux
# package holds. The second is a small runtime with only that package, run as a user without
# rights. No license key is in the image: the owner mounts secrets.toml. See
# deploy/docker-compose.yml for a complete example.

ARG RUST_IMAGE=rust:1.98.1-slim-bookworm
ARG RUNTIME_IMAGE=gcr.io/distroless/static-debian12:nonroot

FROM ${RUST_IMAGE} AS build

# The build number the release workflow gives (1, 2, 3, ...); empty for a build by hand. The
# server names it in its log and compares it with the portal's newest build.
ARG ROMEVI_SERVER_BUILD=

# Zig, through cargo-zigbuild, compiles the C++ parts and links the static (musl) program;
# PowerShell and cargo-about are for the packaging script. All as in CI.
RUN set -eux; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates curl python3-pip; \
    pip3 install --no-cache-dir --break-system-packages ziglang==0.17.1 cargo-zigbuild==0.25.1; \
    curl -fsSL -o /tmp/microsoft.deb https://packages.microsoft.com/config/debian/12/packages-microsoft-prod.deb; \
    dpkg -i /tmp/microsoft.deb; \
    rm /tmp/microsoft.deb; \
    apt-get update; \
    apt-get install -y --no-install-recommends powershell; \
    rm -rf /var/lib/apt/lists/*

WORKDIR /src
# rust-toolchain.toml pins the compiler; the musl target is added to it.
COPY rust-toolchain.toml ./
RUN set -eux; \
    rustup toolchain install; \
    rustup target add x86_64-unknown-linux-musl
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo install --locked cargo-about --features cli

COPY . .
# The image's server knows it runs in the image: it names newer builds and leaves updating to
# a new image.
ENV ROMEVI_SERVER_PACKAGE=image
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    set -eux; \
    ROMEVI_SERVER_BUILD="${ROMEVI_SERVER_BUILD}" \
        cargo zigbuild --release --locked --target x86_64-unknown-linux-musl -p romevi-server --bin romevi-server -p romevi-relay --bin romevi-relay; \
    pwsh -NoProfile -File scripts/Package-Server.ps1 -Platform Linux -OutputDirectory /out/package; \
    rm /out/package.zip

# The server's folder: the .toml files (mounted), resources and db (volumes).
# A new resources volume starts with the package's example resources and the resource that spawns
# players, which the starter server.toml starts.
RUN set -eux; \
    mkdir -p /out/romevi/db; \
    cp -a /out/package/resources /out/romevi/resources; \
    cp -a templates/resources/spawnmanager /out/romevi/resources/spawnmanager

FROM ${RUNTIME_IMAGE}

ARG ROMEVI_SERVER_BUILD=
ARG ROMEVI_SERVER_REVISION=

LABEL org.opencontainers.image.title="ROME VI server" \
      org.opencontainers.image.description="ROME VI's dedicated free-roam multiplayer server" \
      org.opencontainers.image.source="https://github.com/bardaexe/romevi-server" \
      org.opencontainers.image.url="https://docs.romevi.net/owners/docker" \
      org.opencontainers.image.documentation="https://docs.romevi.net/owners/docker" \
      org.opencontainers.image.licenses="LicenseRef-ROMEVI-1.0" \
      org.opencontainers.image.vendor="ROME VI" \
      org.opencontainers.image.version="${ROMEVI_SERVER_BUILD}" \
      org.opencontainers.image.revision="${ROMEVI_SERVER_REVISION}"

# The package: the program, its license texts, the starter files, the notes and the skills.
COPY --from=build --chown=0:0 /out/package /opt/romevi
# The server's folder, owned by the image's user (nonroot, 65532) so new volumes are writable.
COPY --from=build --chown=65532:65532 /out/romevi /romevi

USER 65532:65532
WORKDIR /romevi
VOLUME ["/romevi/resources", "/romevi/db"]

# One UDP port carries everything (QUIC): games, launchers, voice and the portal's check.
EXPOSE 46060/udp

# Asks the running server who is on, over the loopback (the server must listen on 0.0.0.0 or
# 127.0.0.1 at port 46060; with another port, override the health check).
HEALTHCHECK --interval=30s --timeout=10s --start-period=60s --retries=3 \
    CMD ["/opt/romevi/romevi-server", "inspect", "--server", "127.0.0.1:46060"]

# SIGINT: the server stops its resources and releases its license lease, as on Ctrl+C.
STOPSIGNAL SIGINT
ENTRYPOINT ["/opt/romevi/romevi-server"]
CMD ["serve", "--config", "/romevi/server.toml"]
