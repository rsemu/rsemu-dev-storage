# rsemu-dev-storage

[![CI](https://github.com/rsemu/rsemu-dev-storage/actions/workflows/ci.yml/badge.svg)](https://github.com/rsemu/rsemu-dev-storage/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/rsemu-dev-storage.svg)](https://crates.io/crates/rsemu-dev-storage)
[![docs.rs](https://img.shields.io/docsrs/rsemu-dev-storage)](https://docs.rs/rsemu-dev-storage)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Storage devices for the rsemu emulator: ATA, AHCI, NVMe, SCSI, SD, NOR flash, PSRAM, disk images.

Part of [rsemu](https://github.com/rsemu/rsemu), a multiplatform emulator in
pure Rust built bottom-up on a generic framework. rsemu is split into one
crate per family (CPU cores, device families, buses, host frontends), each in
its own repository under [github.com/rsemu](https://github.com/rsemu), so a
program can depend on exactly the parts it runs. `rsemu` itself is the CLI and
browser frontend over all of them.

## Using it

```toml
[dependencies]
rsemu-core = { version = "0.1", features = ["std"] }
rsemu-dev-storage = { version = "0.1", features = ["std"] }
```

A device family is used through `rsemu_core::machine::Catalog`:

```rust,ignore
let mut catalog = rsemu_core::machine::Catalog::new();
rsemu_dev_storage::register(&mut catalog)?;
```

Every component is a Cargo feature, with the same name as in `rsemu`. This
crate's own: `dev-ahci`, `dev-ata-atapi`, `dev-ata-disk`, `dev-blk`, `dev-dfuse`, `dev-disc`, `dev-emmc`, `dev-flash-cfi`, `dev-flash-spinor`, `dev-ncr5380`, `dev-ncr53c710`, `dev-nvme` …. A feature that names a component of another rsemu
crate turns that crate on with it. `std` is a default feature;
`--no-default-features` is the `no_std + alloc` build.

Depends on: `rsemu-core`, `rsemu-bus`.

## Developing

The rsemu crates are developed side by side, without a Cargo workspace. Clone
[rsemu-dev](https://github.com/rsemu/rsemu-dev) and run its `clone-all.sh` and
`gen-patch.py`: they check out every crate next to each other and write a
`.cargo/config.toml` in the parent directory whose `[patch.crates-io]` points
each `rsemu-*` dependency at its local checkout.

Design rules, provenance rules and commit conventions are rsemu's:
[CLAUDE.md](https://github.com/rsemu/rsemu/blob/master/CLAUDE.md).

## License

MIT. See [LICENSE](LICENSE).
