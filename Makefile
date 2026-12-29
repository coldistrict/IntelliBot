PORT ?= 3000

.PHONY: install backend-sync pages start mac-app native-app native-install native-test dev build typecheck db-up db-down

install:
	pnpm install

backend-sync:
	cd backend && uv sync

# Rebuild the pages if they changed. Empty the folder first, because a cached build only adds files.
pages:
	rm -rf frontend/out
	pnpm exec turbo run build --filter=frontend

# Run the whole app from one Python process.
start: pages
	cd backend && exec uv run --project . uvicorn app.main:app --host 127.0.0.1 --port $(PORT)

# Build IntelliBot.app, a Mac window that starts and stops the app by itself.
mac-app: pages
	./mac/build.sh

# Build the Rust and Swift app. See docs/NATIVE_APP.md.
native-app:
	./native/build.sh

native-install:
	./native/install.sh

native-test:
	cd native && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
	./native/test-app.sh

# Two reloading servers for changing the code: pages on 3000, API on 8000.
dev:
	pnpm dev

build:
	pnpm build

typecheck:
	pnpm typecheck

db-up:
	docker compose up -d postgres

db-down:
	docker compose down
