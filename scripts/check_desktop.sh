#!/bin/sh
# The desktop checks on the build server, from the repository root. /cache outlives a run.
#   check_desktop.sh fetch    gets Rust and the crates, the only step with the deploy key
#   check_desktop.sh build    compiles and tests without the key
set -eu
export CARGO_HOME=/cache/cargo
limit_mb=10240

case "$1" in
fetch)
    if [ "$(du -sm /cache | cut -f1)" -gt "$limit_mb" ]; then
        echo "The cache is over $limit_mb MB: starting it again."
        rm -rf /cache/target /cache/cargo /cache/apt
    fi
    mkdir -p /root/.ssh
    printf '%s\n' "$TELEMETRY_KEY" > /root/.ssh/key
    chmod 600 /root/.ssh/key
    echo '[ssh.github.com]:443 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl' > /root/.ssh/known_hosts
    export GIT_SSH_COMMAND='ssh -i /root/.ssh/key -o IdentitiesOnly=yes'
    git config --global url.ssh://git@ssh.github.com:443/samhqapp/samhq-telemetry-rs.insteadOf \
        https://github.com/samhqapp/samhq-telemetry-rs
    # The Rust of this image, without the extra parts rust-toolchain.toml names.
    version=$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)
    export RUSTUP_TOOLCHAIN="$version"
    CARGO_NET_GIT_FETCH_WITH_CLI=true cargo fetch --locked
    # The build step runs on another image and takes this Rust along.
    if [ "$(cat /cache/rust/version 2> /dev/null)" != "$version" ]; then
        rm -rf /cache/rust
        cp -r "$(rustc --print sysroot)" /cache/rust
        echo "$version" > /cache/rust/version
    fi
    ;;
build)
    export DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
    mkdir -p /cache/apt/partial
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends -o Dir::Cache::archives=/cache/apt \
        -o APT::Keep-Downloaded-Packages=true \
        ca-certificates git rsync build-essential clang libclang-dev cmake pkg-config \
        libfontconfig-dev libfreetype-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
        libx11-dev libx11-xcb-dev libxcb1-dev libxcb-xkb-dev libxi-dev libxrandr-dev libssl-dev \
        libzstd-dev libasound2-dev libvulkan-dev libdbus-1-dev libgtk-3-dev libxdo-dev libxtst-dev \
        libayatana-appindicator3-dev libxcb-xinput-dev libxcb-xtest0-dev libxcb-randr0-dev \
        libxcb-shape0-dev libxcb-xfixes0-dev libpulse-dev \
        mesa-vulkan-drivers fonts-dejavu-core fontconfig > /tmp/apt.log 2>&1 || {
        tail -30 /tmp/apt.log
        exit 1
    }
    apt-get autoclean -qq -o Dir::Cache::archives=/cache/apt

    # A fresh clone has new dates on every file. Here only files with other content get one, so
    # cargo builds just what changed.
    rsync -rlpc --delete --exclude=/.git ./ /cache/src/
    cd /cache/src
    export PATH="/cache/rust/bin:$PATH" CARGO_TARGET_DIR=/cache/target CARGO_NET_OFFLINE=true \
        CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 GGML_NATIVE=OFF \
        CARGO_TERM_COLOR=never
    cargo test --locked -p hushpen-core
    cargo check --locked -p hushpen-app --tests
    if [ "${CI_COMMIT_BRANCH:-}" = master ]; then
        # The pictures show the data folder, which is in the temp folder, as "~/...".
        HOME=/tmp TMPDIR=/tmp cargo test --locked -p hushpen-app --features pixel-tests --test pixel \
            -- --test-threads=2
    fi
    du -sh /cache/*
    ;;
esac
