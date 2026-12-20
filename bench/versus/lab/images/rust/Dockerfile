FROM rust:1.99.1-slim
RUN apt-get update && apt-get install -y --no-install-recommends git && rm -rf /var/lib/apt/lists/*
ENV CARGO_NET_OFFLINE=true
# re:agent runs commands without RUSTUP_HOME and CARGO_HOME; rustup then looks in the home folder.
RUN ln -s /usr/local/rustup /root/.rustup && ln -s /usr/local/cargo /root/.cargo
WORKDIR /work
