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

Add these dependencies to `Cargo.toml`.

```toml
[dependencies]
rsemu-core = "0.2"
rsemu-dev-storage = { version = "0.2", features = ["dev-flash-spinor"] }
```

Put this in `src/main.rs` and run `cargo run` to check the registered classes.

```rust
use rsemu_core::machine::Catalog;

fn main() -> rsemu_core::Result<()> {
    let mut catalog = Catalog::new();
    rsemu_dev_storage::register(&mut catalog)?;
    assert!(catalog.registry().get("flash.spinor").is_some());
    Ok(())
}
```

Component features include `dev-ahci`, `dev-ata-atapi`, `dev-ata-disk`,
`dev-blk`, `dev-dfuse`, `dev-disc`, `dev-emmc`, `dev-flash-cfi`,
`dev-flash-spinor`, `dev-ncr5380`, `dev-ncr53c710`, `dev-nvme`.
The only default feature is `std`. See [Cargo.toml](Cargo.toml) for the full
feature list. For a `no_std` build with `alloc`, set `default-features = false`
on both dependencies and keep the component features you need.

The rsemu dependencies declared by this crate are `rsemu-core`, `rsemu-bus`.

## SD memory on SPI

Enable `dev-sd-spi` for the SPI target and SD card. A machine can attach
an optional drive named `sd` to chip select 0 on the bus `spi0`.

```text
object reader "sd.spi" { bus = "spi0", cs = 0, slot = "sd0" }
object card "sd.card" { slot = "sd0", mode = "spi", drive = "sd" }
```

Supply `--drive sd=card.img` to insert the image. Without a drive, this
socket is empty. Add `size = 8M` to the card for a blank fallback.

Use transactional SPI mode 0 with eight-bit MSB-first words. Select
`Some(ChipSelect(0))`, transfer all six bytes of CMD0, then clock `0xff`
until the card answers `0x01`. Call `select(None)` between command groups.
Keep the card selected through each command, response and data block,
including its two CRC bytes. CMD55 and ACMD41 can use separate selections.
The SPI adapter and card save their in-flight state separately. A restoring
master uses `restore_select` to resume a transfer without a new select edge.

## Developing

Clone [rsemu-dev](https://github.com/rsemu/rsemu-dev) and run these commands
from its root.

```sh
./clone-all.sh
cd crates/rsemu-dev-storage
cargo test --all-features
```

The script checks out the crates side by side and writes
`crates/.cargo/config.toml`. Run Cargo inside the crate directory to use
the local dependencies. Each checkout has its own Git history.

See [the project guidelines](https://github.com/rsemu/rsemu/blob/master/CLAUDE.md)
for design rules, source provenance and commit conventions.

## License

MIT. See [LICENSE](LICENSE).
