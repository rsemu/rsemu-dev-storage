//! The `dev-storage` family's registration (`docs/split/design.md` §1.2,
//! row 23): disks, their controllers and the media behind them — NOR flash,
//! PSRAM, SD, ATA, AHCI, NVMe, SCSI and its three controllers, and DfuSe
//! images.
//!
//! The family spans several modules of [`crate::dev`], none of which is
//! compiled for every member, so its `register` lives here, always compiled,
//! with one `#[cfg]` arm per component.

#![cfg_attr(not(feature = "std"), no_std)]
#![cfg_attr(docsrs, feature(doc_cfg))]

extern crate alloc;

/// Package version of this crate, for recording the build alongside a snapshot.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// Path-preserving imports (rsemu docs/split/design.md §1.1). The code here
// moved out of the rsemu monolith and still names `crate::core::…`,
// `crate::dev::…` and so on; these resolve those paths to the crates that
// hold them now. Transitional: the paths can be rewritten to the direct form
// at leisure.
#[allow(unused_imports)]
use rsemu_bus as bus;
#[allow(unused_imports)]
use rsemu_core as core;
#[allow(unused_imports)]
use rsemu_core::host;
#[allow(unused_imports)]
use rsemu_core::machine;
#[allow(unused_imports)]
pub(crate) mod dev {
    pub(crate) use crate as storage;
    #[cfg(feature = "dev-ahci")]
    pub(crate) use crate::ahci;
    #[cfg(feature = "dev-ata-disk")]
    pub(crate) use crate::ata;
    #[cfg(feature = "dev-blk")]
    pub(crate) use crate::blk;
    #[cfg(feature = "dev-dfuse")]
    pub(crate) use crate::dfuse;
    #[cfg(feature = "dev-disc")]
    pub(crate) use crate::disc;
    #[cfg(any(feature = "dev-flash-cfi", feature = "dev-flash-spinor"))]
    pub(crate) use crate::flash;
    #[cfg(feature = "dev-ncr53c710")]
    pub(crate) use crate::ncr53c710;
    #[cfg(feature = "dev-ncr5380")]
    pub(crate) use crate::ncr5380;
    #[cfg(feature = "dev-nvme")]
    pub(crate) use crate::nvme;
    #[cfg(feature = "dev-psram-qspi")]
    pub(crate) use crate::psram;
    #[cfg(feature = "dev-scsi")]
    pub(crate) use crate::scsi;
    #[cfg(feature = "dev-sd-card")]
    pub(crate) use crate::sd;
    #[cfg(feature = "dev-wd33c93")]
    pub(crate) use crate::wd33c93;
    pub(crate) use rsemu_core::dev::*;
    pub(crate) use rsemu_core::dt::fdt;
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
/// [`Catalog`](crate::machine::Catalog), under the family key `dev-storage`: its
/// classes, bindings, schemas and snapshot migrations (`docs/split/design.md`
/// §2.1). A second call is a no-op.
///
/// # Errors
///
/// If another family already claimed one of the classes or migration steps.
// Every component is optional, and a build with none still compiles this
// module.
#[allow(unused_variables)]
pub fn register(c: &mut crate::machine::Catalog) -> crate::core::Result<()> {
    c.versioned_family("dev-storage", crate::VERSION, |c| {
        #[cfg(any(feature = "dev-flash-cfi", feature = "dev-flash-spinor"))]
        c.add_classes(
            crate::dev::flash::register,
            crate::dev::flash::bind,
            crate::dev::flash::schemas(),
        )?;
        #[cfg(feature = "dev-psram-qspi")]
        c.add_classes(
            crate::dev::psram::register,
            crate::dev::psram::bind,
            [crate::dev::psram::schema()],
        )?;
        #[cfg(feature = "dev-sd-card")]
        c.add_classes(
            crate::dev::sd::register,
            crate::dev::sd::bind,
            crate::dev::sd::schemas(),
        )?;
        #[cfg(feature = "dev-ata-disk")]
        c.add_classes(
            crate::dev::ata::register,
            crate::dev::ata::bind,
            crate::dev::ata::schemas(),
        )?;
        #[cfg(feature = "dev-scsi")]
        c.add_classes(
            crate::dev::scsi::register,
            crate::dev::scsi::bind,
            crate::dev::scsi::schemas(),
        )?;
        #[cfg(feature = "dev-wd33c93")]
        c.add_classes(
            crate::dev::wd33c93::register,
            crate::dev::wd33c93::bind,
            [crate::dev::wd33c93::schema()],
        )?;
        #[cfg(feature = "dev-ncr53c710")]
        c.add_classes(
            crate::dev::ncr53c710::register,
            crate::dev::ncr53c710::bind,
            [crate::dev::ncr53c710::schema()],
        )?;
        #[cfg(feature = "dev-ncr5380")]
        c.add_classes(
            crate::dev::ncr5380::register,
            crate::dev::ncr5380::bind,
            [crate::dev::ncr5380::schema()],
        )?;
        #[cfg(feature = "dev-ahci")]
        c.add_classes(
            crate::dev::ahci::register,
            crate::dev::ahci::bind,
            [crate::dev::ahci::schema()],
        )?;
        #[cfg(feature = "dev-nvme")]
        c.add_classes(
            crate::dev::nvme::register,
            crate::dev::nvme::bind,
            [crate::dev::nvme::schema()],
        )?;
        #[cfg(feature = "dev-dfuse")]
        c.add_classes(
            crate::dev::dfuse::register,
            crate::dev::dfuse::bind,
            [crate::dev::dfuse::schema()],
        )?;
        #[cfg(feature = "dev-flash-spinor")]
        crate::dev::flash::spinor::migrations(c.migrations_mut())?;
        Ok(())
    })
}
