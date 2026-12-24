FROM node:24.12-slim

ENV PNPM_HOME="/pnpm"
ENV RUSTUP_HOME="/usr/local/rustup"
ENV CARGO_HOME="/usr/local/cargo"
ENV PATH="$PNPM_HOME:$CARGO_HOME/bin:$PATH"
ENV NPM_CONFIG_STORE_DIR=/tmp/pnpm-store
# Enable pnpm via corepack which is preferred for Node 22+
RUN corepack enable

# `pnpm test` compiles the native runner: it needs the toolchain
# rust/rust-toolchain.toml names, a linker, and certificates for cargo.
RUN apt-get update \
  && apt-get install -y --no-install-recommends ca-certificates gcc libc6-dev \
  && rm -rf /var/lib/apt/lists/*
COPY --from=rust:1.98.1-bookworm /usr/local/rustup /usr/local/rustup
COPY --from=rust:1.98.1-bookworm /usr/local/cargo /usr/local/cargo
RUN rustup component add clippy rustfmt

WORKDIR /app

# Copy package config files for caching
COPY package.json pnpm-lock.yaml* pnpm-workspace.yaml .prettierignore eslint.config.js vite.config.ts tsconfig.json tsconfig.eslint.json ./

# Install dependencies (including dev deps)
# This layer will be cached unless package files change
RUN pnpm install --frozen-lockfile

# Copy the rest of the code
COPY . .

# Ensure typescript presence
# RUN pnpm list typescript

CMD ["pnpm", "test"]
