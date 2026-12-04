default:
    @just --list

# Prepare development dependencies
setup:
    rustup component add clippy rustfmt llvm-tools-preview
    command -v cargo-llvm-cov >/dev/null || cargo install --locked cargo-llvm-cov
    cargo fetch --locked

run *args:
    cargo run --bin better-fonts -- {{args}}

run-ai *args:
    AGENT=1 cargo run --bin better-fonts -- {{args}}

fmt:
    cargo fmt --package better-fonts-cli

lint:
    cargo fmt --package better-fonts-cli -- --check
    cargo clippy --all-targets -- -D warnings

test:
    mkdir -p .tmp
    cargo test --all-targets

coverage:
    mkdir -p .tmp
    cargo llvm-cov --all-targets --fail-under-lines 90 --json --output-path .tmp/coverage-final.json

check: lint test coverage

build:
    cargo build --release --bin better-fonts
    mkdir -p bin
    cp target/release/better-fonts bin/better-fonts

# Remove ignored, reinstallable outputs and expired scratch files
clean:
    #!/bin/sh
    set -eu
    git config --no-includes --file .cleanup --list >/dev/null
    targets=$(git config --no-includes --file .cleanup --get-all clean.path) || test "$?" -eq 1
    printf '%s\n' "$targets" | while IFS= read -r target; do
        case "$target" in
            '') continue ;;
            /*|../*|*/../*|*/..|..|.|./*|*/./*) exit 1 ;;
            */) [ -d "$target" ] && [ ! -L "${target%/}" ] || continue ;;
            *) [ -f "$target" ] && [ ! -L "$target" ] || continue ;;
        esac
        git --literal-pathspecs clean -fdX -- "$target"
    done
    if [ -d .tmp ] && [ ! -L .tmp ] && git check-ignore -q -- .tmp/; then
        find .tmp -xdev -mindepth 1 -maxdepth 1 -type f -mtime +0 -ctime +0 \
            -exec git --literal-pathspecs clean -fX -- {} +
    fi
