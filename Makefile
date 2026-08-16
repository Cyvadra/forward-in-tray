.PHONY: install check test build build-macos build-macos-x64 build-macos-arm64 \
	build-windows build-windows-x64 build-windows-arm64 guard-macos guard-windows clean

install:
	npm ci

check:
	npm run build
	cargo fmt --check --manifest-path src-tauri/Cargo.toml
	cargo test --manifest-path src-tauri/Cargo.toml
	cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings

test: check

build:
ifeq ($(OS),Windows_NT)
	$(MAKE) build-windows
else ifeq ($(shell uname -s),Darwin)
	$(MAKE) build-macos
else
	$(error Unsupported host: build Windows on Windows or macOS on macOS)
endif

guard-macos:
ifneq ($(shell uname -s),Darwin)
	$(error build-macos must run on macOS)
endif

guard-windows:
ifneq ($(OS),Windows_NT)
	$(error build-windows must run on Windows; use a Windows machine or the GitHub Actions workflow)
endif

build-macos: guard-macos install
	npm run tauri build -- --bundles app,dmg $(if $(TAURI_TARGET),--target $(TAURI_TARGET))

build-macos-x64: TAURI_TARGET = x86_64-apple-darwin
build-macos-x64: build-macos

build-macos-arm64: TAURI_TARGET = aarch64-apple-darwin
build-macos-arm64: build-macos

build-windows: guard-windows install
	npm run tauri build -- --bundles nsis $(if $(TAURI_TARGET),--target $(TAURI_TARGET))

build-windows-x64: TAURI_TARGET = x86_64-pc-windows-msvc
build-windows-x64: build-windows

build-windows-arm64: TAURI_TARGET = aarch64-pc-windows-msvc
build-windows-arm64: build-windows

clean:
	cargo clean --manifest-path src-tauri/Cargo.toml