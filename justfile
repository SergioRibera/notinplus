set shell := ["bash", "-cu"]

image := "sergioribera/rust-android:1.98-sdk-36"
mount := "-v $(pwd)/../:/src -v $(pwd)/../../sismo:/sismo -v $HOME/.android:/root/.android -v gradle-cache:/root/.gradle -v cargo-cache:/root/.cargo"

# Desktop build (host toolchain).
build:
    cargo build --release

test:
    cargo test --all-targets

# Regenerate nix/Cargo.nix (one derivation per crate) after Cargo.lock changes.
cargo-nix:
    nix run --inputs-from . nixpkgs#crate2nix -- generate -f Cargo.toml -o nix/Cargo.nix -h nix/crate-hashes.json

# Tag a release (release.toml); dry run unless `--execute`: `just release "" --execute`, `just release minor --execute`.
release level="" *flags="":
    cargo release {{level}} --workspace {{flags}}

fmt:
    cargo fmt --all
    cargo clippy --all-targets -- -D warnings

remove-freya:
  docker run --rm -it -v cargo-cache:/root/.cargo --entrypoint bash
  sergioribera/rust-android:1.98-sdk-36 \
    -c 'find /root/.cargo -path "*freya-skia-bindings*" -name "skia-binaries-*" -print -delete; \
        find / -name "skia-binaries-*.tar.gz" 2>/dev/null -print -delete'

# Nuke every `libnotinplus.so` cargo/gradle keeps around.
#
# `gradle clean` alone only wipes `android/*/build/`; the cargo `target/`
# still holds stale `.so`s that Gradle then repackages into the next APK
# (its stage tasks stay up-to-date when the cargo output timestamp
# hasn't moved). Explicit `find … -delete` for the `.so`s so a bare
# `just clean` guarantees the next build re-links from scratch.
clean:
    sudo find . -type f -name "libnotinplus.so" -delete
    docker run --rm -it {{mount}} \
        -w /src/notinplus/android \
        --entrypoint bash {{image}} \
        -c 'gradle clean --no-daemon'

# Android — Rust built by Nix (release profile, cached in attic), Gradle
# packages it. Debug APKs install as `rs.sergioribera.notinplus.dev`.
build-android:
    nix run .#android-gradle -- :app:assembleDebug

# Same, but cargo compiles incrementally inside the rust-android image.
build-android-docker:
    docker run --rm -it {{mount}} \
        -w /src/notinplus/android \
        --entrypoint bash {{image}} \
        -c 'gradle :app:assembleDebug --no-daemon'

# Play Store internal release bundle. Requires ANDROID_RELEASE_* env.
release-android:
    docker run --rm -it {{mount}} \
        -w /src/notinplus/android \
        --entrypoint bash {{image}} \
        -c 'gradle :app:bundleRelease --no-daemon && \
            java -jar $BUNDLETOOL_PATH build-apks --overwrite --mode=universal \
              --bundle=app/build/outputs/bundle/release/app-release.aab \
              --output=app/build/outputs/bundle/release/app-release.apks && \
            cd app/build/outputs/bundle/release && rm -f universal.apk && \
            unzip -o app-release.apks universal.apk'

install-android:
    adb install -r android/app/build/outputs/apk/debug/app-debug.apk

# Universal APK extracted by `release-android`; host adb sees the device.
install-android-release:
    adb install -r android/app/build/outputs/bundle/release/universal.apk

# iOS — regenerate the .xcodeproj (idempotent) and build for the simulator.
build-ios:
    cd ios && xcodegen generate && \
        xcodebuild -project NotinplusApp.xcodeproj \
                   -scheme  NotinplusApp \
                   -destination 'generic/platform=iOS Simulator' build

# Desktop distribution bundles via nix-bundle-app.
bundle-desktop:
    nix build .#bundles

# Run the desktop shell (uses the mock runtime + emulator thread).
android: (clean) (build-android) (install-android)
android-release: (clean) (release-android) (install-android-release)

# Run the desktop shell (uses the mock runtime + emulator thread).
run:
    cargo run
