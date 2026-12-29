# Mirrors the environment of the `release` workflow (`.github/workflows/release.yml`),
# so the release build can be reproduced locally:
#
#     ./containers/development.sh build-release-image
#     ./containers/development.sh build-release
#
# The container's entry point runs the same steps as the workflow.

FROM ubuntu:24.04

ENV DEBIAN_FRONTEND=noninteractive

# The workflow's apt dependencies, plus a host C compiler for `build.rs` scripts.
RUN apt-get update \
    && apt-get install --yes --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        jq \
        patchelf \
        pkg-config \
        unzip \
        wget \
        zip \
    && rm -rf /var/lib/apt/lists/*

# Nightly Rust, with the armhf (Kobo) target.
ENV CARGO_HOME=/opt/cargo
ENV RUSTUP_HOME=/opt/rustup
ENV PATH="${PATH}:/opt/cargo/bin"
ENV RUSTUP_TOOLCHAIN=nightly
RUN curl https://sh.rustup.rs -sSf | sh -s -- -y --default-toolchain nightly --profile minimal \
        --target arm-unknown-linux-gnueabihf --no-modify-path \
    && chmod --recursive 777 /opt/cargo /opt/rustup

# Runs the release steps as the invoking user, so the build artifacts stay owned by them.
# The entry point arguments are the repository-relative scripts to run.
WORKDIR /opt/ao3-reader
COPY --chmod=755 entrypoint.sh /usr/local/bin/ao3-reader-entrypoint
ENTRYPOINT ["/usr/local/bin/ao3-reader-entrypoint"]
