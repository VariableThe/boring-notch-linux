# Boring Notch for Wayland
- Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, and `cargo build --release --locked`.
- Confirm the built entry point with `./notch --version` and test the optional helper contract with the inert fixtures in `examples/`.
- Do not commit build outputs, live screenshots, account data, environment files, or actual agenda records.
- Use temporary state and a private test session for runtime tests. Do not start audio playback, a camera, a transfer, or change compositor settings in someone's session during automated checks.
- No system services or autostart are required. Keep network and device features opt-in or explicitly activated as documented.
