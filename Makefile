# re:agent
#
#   make          build ./reagent from rust/
#   make check    format check and the offline suite; needs no credentials
#   make live     conformance runs against both providers; reads ./.env or main checkout .env in a worktree
#   make tty-check  drive the Rust chat in a pseudo-terminal and check the screen; offline
#   make probe-model MODEL=id  which reasoning efforts a model accepts; 8 small paid requests; reads .env like make live

.PHONY: all build check live tty-check probe-model

all: build

# The toolchain CI uses.
RUST_TOOLCHAIN ?= 1.99.1
CARGO = cargo +$(RUST_TOOLCHAIN)

# install replaces the file rather than rewriting it, so a running ./reagent is not disturbed.
build:
	cd rust && $(CARGO) build --release --locked
	install rust/target/release/reagent reagent

# In-process tests read the real environment, so a developer's credential commands would run inside them.
CREDENTIAL_COMMANDS = REAGENT_OPENAI_API_KEY_COMMAND REAGENT_ANTHROPIC_API_KEY_COMMAND \
	REAGENT_ANTHROPIC_AUTH_TOKEN_COMMAND REAGENT_GEMINI_API_KEY_COMMAND

check:
	cd rust && $(CARGO) fmt --check
	cd rust && env $(addprefix -u ,$(CREDENTIAL_COMMANDS)) $(CARGO) test --locked

# Loads ./.env first, otherwise the main checkout's .env in a linked worktree.
# Only the path is printed, never the keys. A partial .env runs what it can;
# no provider key at all is an error rather than a quiet pass.
load_env = env_file=; \
	if [ -f ./.env ]; then env_file=./.env; \
	else common_dir=$$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null) || common_dir=; \
		if [ "$$(basename "$$common_dir")" = .git ] && [ -f "$$(dirname "$$common_dir")/.env" ]; then env_file="$$(dirname "$$common_dir")/.env"; fi; \
	fi; \
	if [ -n "$$env_file" ]; then echo "loading $$env_file"; set -a; . "$$env_file"; set +a; \
	else echo "no .env found"; fi
live:
	@$(load_env); \
	if [ -z "$$OPENAI_API_KEY" ] && [ -z "$$ANTHROPIC_API_KEY" ]; then \
		echo "no OPENAI_API_KEY or ANTHROPIC_API_KEY set; copy .env.example to .env and fill it in"; \
		exit 1; \
	fi; \
	cd rust && REAGENT_LIVE_TESTS=1 $(CARGO) test --locked --test live -- --nocapture --test-threads=1

# Drives ./reagent through bench/tty's scenarios, which exercise the real
# terminal path that unit tests cannot: a pty, its buffer and flags, and the
# cursor-report round trip. Needs python3; no keys or network.
tty-check: build
	python3 bench/tty/check.py ./reagent

# Paid: one request per effort level, one without an effort and one made-up control.
probe-model: build
	@$(load_env); python3 bench/model_probe.py ./reagent "$(MODEL)"

