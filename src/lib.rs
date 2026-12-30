//! The `dev-storage` family's registration (`docs/split/design.md` §1.2,
//! row 23): disks, their controllers and the media behind them — NOR flash,
//! PSRAM, SD, ATA, AHCI, NVMe, SCSI and its three controllers, and DfuSe
//! images.
//!
//! Each device has its own feature gate. [`register`] adds the enabled
//! components to a catalog.

#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

/// Package version of this crate, for recording the build alongside a snapshot.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Capture exactly the logical capacity, including a card's erased tail.
/// Length prefixes in the wire format are 64-bit even on a 32-bit host.
/// Never truncate a drive to the host's pointer width or keep a partial
/// image after a read error.
#[cfg(any(
    feature = "dev-ata-disk",
    feature = "dev-scsi",
    feature = "dev-nvme",
    feature = "dev-sd-card",
    feature = "dev-psram-qspi",
    feature = "dev-flash-cfi",
    feature = "dev-flash-spinor",
))]
fn capture(
    w: &mut rsemu_core::state::ChunkWriter<'_>,
    capacity: u64,
    read: impl FnOnce(&mut [u8]) -> rsemu_core::Result<()>,
) -> rsemu_core::Result<()> {
    let len = usize::try_from(capacity).map_err(|_| {
        rsemu_core::Error::State(alloc::format!(
            "cannot capture {capacity} bytes on this host"
        ))
    })?;
    w.write_bytes_with(len, read)
}

#[cfg(feature = "dev-ata-disk")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-ata-disk")))]
pub mod ata;

#[cfg(feature = "dev-ahci")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-ahci")))]
pub mod ahci;

#[cfg(feature = "dev-nvme")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-nvme")))]
pub mod nvme;

#[cfg(feature = "dev-scsi")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-scsi")))]
pub mod scsi;

#[cfg(feature = "dev-wd33c93")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-wd33c93")))]
pub mod wd33c93;

#[cfg(feature = "dev-ncr5380")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-ncr5380")))]
pub mod ncr5380;

#[cfg(feature = "dev-ncr53c710")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-ncr53c710")))]
pub mod ncr53c710;

#[cfg(feature = "dev-disc")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-disc")))]
pub mod disc;

#[cfg(feature = "dev-sd-card")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-sd-card")))]
pub mod sd;

#[cfg(any(feature = "dev-flash-cfi", feature = "dev-flash-spinor"))]
#[cfg_attr(
    docsrs,
    doc(cfg(any(feature = "dev-flash-cfi", feature = "dev-flash-spinor")))
)]
pub mod flash;

#[cfg(feature = "dev-psram-qspi")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-psram-qspi")))]
pub mod psram;

#[cfg(feature = "dev-blk")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-blk")))]
pub mod blk;

#[cfg(feature = "dev-dfuse")]
#[cfg_attr(docsrs, doc(cfg(feature = "dev-dfuse")))]
pub mod dfuse;

/// Register the `dev-storage` components this build has with a
/// [`Catalog`](rsemu_core::machine::Catalog), under the family key `dev-storage`: its
/// classes, bindings, schemas and snapshot migrations (`docs/split/design.md`
/// §2.1). A second call is a no-op.
///
/// # Errors
///
/// If another family already claimed one of the classes or migration steps.
// Every component is optional, and a build with none still compiles this
// module.
#[allow(unused_variables)]
pub fn register(c: &mut rsemu_core::machine::Catalog) -> rsemu_core::Result<()> {
    c.versioned_family("dev-storage", crate::VERSION, |c| {
        #[cfg(any(feature = "dev-flash-cfi", feature = "dev-flash-spinor"))]
        c.add_classes(
            crate::flash::register,
            crate::flash::bind,
            crate::flash::schemas(),
        )?;
        #[cfg(feature = "dev-psram-qspi")]
        c.add_classes(
            crate::psram::register,
            crate::psram::bind,
            [crate::psram::schema()],
        )?;
        #[cfg(feature = "dev-sd-card")]
        c.add_classes(crate::sd::register, crate::sd::bind, crate::sd::schemas())?;
        #[cfg(feature = "dev-ata-disk")]
        c.add_classes(
            crate::ata::register,
            crate::ata::bind,
            crate::ata::schemas(),
        )?;
        #[cfg(feature = "dev-scsi")]
        c.add_classes(
            crate::scsi::register,
            crate::scsi::bind,
            crate::scsi::schemas(),
        )?;
        #[cfg(feature = "dev-wd33c93")]
        c.add_classes(
            crate::wd33c93::register,
            crate::wd33c93::bind,
            [crate::wd33c93::schema()],
        )?;
        #[cfg(feature = "dev-ncr53c710")]
        c.add_classes(
            crate::ncr53c710::register,
            crate::ncr53c710::bind,
            [crate::ncr53c710::schema()],
        )?;
        #[cfg(feature = "dev-ncr5380")]
        c.add_classes(
            crate::ncr5380::register,
            crate::ncr5380::bind,
            [crate::ncr5380::schema()],
        )?;
        #[cfg(feature = "dev-ahci")]
        c.add_classes(
            crate::ahci::register,
            crate::ahci::bind,
            [crate::ahci::schema()],
        )?;
        #[cfg(feature = "dev-nvme")]
        c.add_classes(
            crate::nvme::register,
            crate::nvme::bind,
            [crate::nvme::schema()],
        )?;
        #[cfg(feature = "dev-dfuse")]
        c.add_classes(
            crate::dfuse::register,
            crate::dfuse::bind,
            [crate::dfuse::schema()],
        )?;
        #[cfg(feature = "dev-flash-spinor")]
        crate::flash::spinor::migrations(c.migrations_mut())?;
        Ok(())
    })
}
