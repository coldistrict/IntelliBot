.PHONY: app install demo test

# Homebrew does not add its Rust to the path.
export PATH := /opt/homebrew/opt/rustup/bin:$(HOME)/.cargo/bin:$(PATH)

# Build native/build/IntelliBot.app.
app:
	./native/build.sh

# Build it and put it in ~/Applications. Quit IntelliBot first.
install:
	./native/install.sh

# Try the app with invented markets and model replies. No keys, no costs.
demo: app
	./native/demo/run.sh

test:
	cd native && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
	./native/test-app.sh
