# `rsemu-dev-storage` fuzz targets

`cargo-fuzz` targets for `rsemu-dev-storage`, moved here from rsemu's own `fuzz/` when
the families split into their own crates.

This is a **separate package, detached from the crate** (`fuzz/Cargo.toml`
carries its own `[workspace]` line), and the crate's `exclude` keeps it out
of the published package: nothing in the crate root builds it, `cargo test`
does not run it, and `libfuzzer-sys` never appears in the crate's dependency
tree. `fuzz/Cargo.toml` says what each target is for; `cargo +nightly fuzz
list` is the list of targets.

| Target            | What it drives                                     | Property |
|---|---|---|
| `dfuse_image`     | `dev::dfuse::Image::parse` and `dev::dfuse::Loader` over a DfuSe (`.dfu`, UM0391) container | never panics; an accepted element describes bytes that exist; `verify-crc` only ever narrows; an element outside every mapped region is refused rather than dropped |
| `flash_cfi`       | `dev::flash::cfi` — the NOR flash MMIO surface and its snapshot chunk | a program only ever clears bits |

### `flash_cfi`

The first per-device target, and the reason `CLAUDE.md` asks for one on every
MMIO surface. A NOR flash has an invariant no guest may break however it drives
the bus: **a program can only clear bits**, and the only thing that puts one
back is an erase, which takes a whole block to `0xff`. The target replays a
fuzzer-chosen command sequence and, after every bus cycle, asserts that each
byte of the array either did not change, lost bits, or became exactly `0xff`.
No unit test can rule that out across an arbitrary command sequence; this can.

It also checks that a debug read answers without moving the state machine, that
a reset clears the command state and not the contents, that a save/load round
trip reproduces the bytes exactly — including a half-issued erase or a staged
write buffer — and that the chunk decoder survives arbitrary bytes.

## Setup (one-time)

```sh
cargo install cargo-fuzz
rustup toolchain install nightly   # cargo-fuzz needs nightly for -Z flags
```

The repository pins stable in `rust-toolchain.toml`, so every command below
needs an explicit `+nightly`.

## Running a target

From the crate root (cargo-fuzz finds `./fuzz` on its own):

```sh
cargo +nightly fuzz build
cargo +nightly fuzz list
mkdir -p /tmp/rsemu-dev-storage-corpus/dfuse_image
cargo +nightly fuzz run dfuse_image \
    /tmp/rsemu-dev-storage-corpus/dfuse_image fuzz/corpus/dfuse_image \
    -- -max_total_time=60
```

Runs pick up `fuzz/corpus/<target>/` by default, and that is the committed
seed corpus: point the writable corpus somewhere else, as above, and pass the
seeds as a second, read-only input. libFuzzer writes new units to the *first*
corpus directory listed.

## Triaging a crash

As in [`rsemu-core`'s fuzz README](https://github.com/rsemu/rsemu-core/blob/master/fuzz/README.md#triaging-a-crash):
decide whose bug it is (a panic in a `fuzz_targets/` frame is a harness bug),
turn it into a unit test in the module that owns the code, and commit the
minimised input as a corpus seed.

### Known upstream crashes

**`blk_image`, `fstool`'s qcow2 writer — open, as of `fstool` 0.4.27.**

```
thread '<unnamed>' panicked at fstool-0.4.27/src/block/qcow2/mod.rs:952:36:
index out of bounds: the len is 0 but the index is 0
```

`Qcow2::ensure_mapping` opens with

```rust
let (l1_idx, l2_idx, _) = self.l1l2.split_addr(vaddr);
let l1_entry = self.l1l2.l1[l1_idx];
```

and indexes the L1 table without checking its length. A header whose
`l1_size` is zero — which the mutator reaches in a couple of thousand
executions from the seed corpus — leaves `l1` empty, and the first write to
any virtual offset panics on `l1[0]`.

rsemu's `docs/upstream/fstool-qcow2-l1-bounds.md` is the written specification, with
the reproducing header and what a fix has to do; the bytes are
`corpus/blk_image/qcow2-l1-size-zero`. **0.4.27 has the same unguarded line**,
so bumping does not help on its own; re-check it on the next bump.

What rsemu can do about it is nothing honest: `dev::blk` hands guest-supplied
image bytes to `fstool` by design, guarding it here would mean parsing the
qcow2 header (the parallel implementation `ROADMAP.md` §7.1 forbids),
`MemResult` has no variant for "the parser aborted", and `catch_unwind` is not
available on every target this crate builds for (`panic = "abort"` on wasm).

What the **harness** does instead is open a qcow2 read-only whatever the input
asked for, so `Image::write_at` answers `Protected` before anything reaches the
backend. The header parse, the refcount walk, the L1/L2 lookup, every read and
both snapshot paths still run against a qcow2, and writes still run against
every other backend — so the job is green and a *second*, unrelated crash in
this target is visible as news again. The gate is one marked block at the top
of `fuzz_targets/blk_image.rs`; delete it with this entry when the fix lands.
