//! SD memory on a transactional SPI bus (`sd.spi`, feature `dev-sd-spi`).
//!
//! ```text
//! object reader "sd.spi" { bus = "spi0", cs = 0, slot = "sd0" }
//! object card "sd.card" { mode = "spi", slot = "sd0", drive = "sd" }
//! ```
//!
//! A run may supply `--drive sd=card.img`. Without a drive the socket starts
//! empty. Add `size = 8M` to the card to use blank media as a fallback.
//! The card owns media, address translation and the SD protocol state.
//! The reader owns SPI framing and the bytes still on their way to or
//! from the card. Both devices participate in snapshots.
//!
//! Use eight-bit, MSB-first transfers in mode 0. Hold chip select low
//! through all six command bytes, the response and any associated data.
//! For instance, select CS0, clock `40 00 00 00 00 95`, then send FF
//! until the response 01 comes back. Release CS0. Select it again for
//! CMD8. CMD55 and ACMD41 may also use separate selections. A rising
//! edge discards a partial frame and ends an open transfer.
//!
//! The slot is preconfigured for SPI. The initial clocks with CS high,
//! card power ramps, and programming delays are outside this model.
//! No MMC, SDIO or wired link. The single-line SD commands implemented
//! by the card are available except for CMD42.
//!
//! Source: SD Association, Physical Layer Simplified Specification v5.10,
//! §§7.2–7.3 (SPI commands, responses and tokens), §4.5 (CRC7 and CRC16).

use super::card::{self, BLOCK, cmd};
use super::{BusMode, DEFAULT_SLOT, Data, Phase, Reply, SdCard, slots};
use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;
use rsemu_bus::spi::{ChipSelect, Format, MAX_CHIP_SELECTS, SpiSlave, buses};
use rsemu_core::device::{Device, DeviceClass, PropertySpec, RealizeCtx, ResetKind};
use rsemu_core::error::{Error, Result};
use rsemu_core::machine::realize::Instance;
use rsemu_core::machine::validate::{ClassSchema, PropSchema};
use rsemu_core::props::{Props, ValueKind};
use rsemu_core::state::{ChunkReader, ChunkWriter, Sink, Source};
use rsemu_core::sync::{LockRank, Mutex};

/// A reader on an SPI bus, connected to an `sd.card` through a named slot.
pub const CLASS_NAME: &str = "sd.spi";

const READ_OCR: u8 = 58;
const CRC_ON_OFF: u8 = 59;
const START: u8 = 0xfe;
const WRITE_MANY: u8 = 0xfc;
const STOP_WRITE: u8 = 0xfd;
const ILLEGAL: u8 = 0x04;
const BAD_CRC: u8 = 0x08;
const PARAMETER: u8 = 0x40;

// §4.5.2, polynomial x^16 + x^12 + x^5 + 1, zero initial remainder.
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    crc
}

// §7.3.2. SPI R1 and the second byte of R2 use their own status encoding.
// The idle bit follows the card's phase *after* the command.
fn status_bits(value: u32) -> (u8, u8) {
    let mut r1 = 0;
    let mut r2 = 0;
    for (flag, first, second) in [
        (card::ILLEGAL_COMMAND, ILLEGAL, 0),
        (card::ERASE_SEQ_ERROR, 0x10, 0),
        (card::ADDRESS_ERROR, 0x20, 0),
        (card::BLOCK_LEN_ERROR, PARAMETER, 0),
        (card::OUT_OF_RANGE, PARAMETER, 0x80),
        (card::ERASE_PARAM, PARAMETER, 0x40),
        (card::WP_VIOLATION, PARAMETER, 0x20),
        (card::LOCK_UNLOCK_FAILED, 0, 0x02),
        (card::CARD_IS_LOCKED, 0, 0x01),
    ] {
        if value & flag != 0 {
            r1 |= first;
            r2 |= second;
        }
    }
    if value & card::CARD_ERROR != 0 && r1 == 0 && r2 == 0 {
        r2 |= 0x04;
    }
    (r1, r2)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
enum Stage {
    #[default]
    Command,
    Read,
    Write,
    WriteMany,
}

#[derive(Debug, Default)]
struct State {
    // Slot contents can change without an intervening transfer. Compare
    // identity before using buffered data. Rebind after snapshot restore.
    owner: Option<Weak<SdCard>>,
    stage: Stage,
    command: Vec<u8>,
    response: VecDeque<u8>,
    write: Vec<u8>,
    crc_on: bool,
    status: u8,
}

impl State {
    fn matches(&self, card: &Arc<SdCard>) -> bool {
        self.owner
            .as_ref()
            .is_none_or(|owner| owner.as_ptr() == Arc::as_ptr(card))
    }

    fn deselect(&mut self, card: &SdCard) {
        if self.stage != Stage::Command {
            card.abort();
        }
        self.stage = Stage::Command;
        self.command.clear();
        self.response.clear();
        self.write.clear();
    }

    fn block(&mut self, data: &[u8]) {
        self.response.push_back(START);
        self.response.extend(data);
        self.response.extend(crc16(data).to_be_bytes());
    }

    fn read(&mut self, card: &SdCard) {
        let mut block = [0; BLOCK as usize];
        let len = card.transfer_len().unwrap_or(0);
        if len == 0 || len > block.len() || card.read_data(&mut block[..len]) != Data::Moved {
            self.response.push_back(0x08); // out-of-range data error
            self.stage = Stage::Command;
            return;
        }
        self.block(&block[..len]);
        if card.phase() != Phase::SendingData {
            self.stage = Stage::Command;
        }
    }

    fn write_byte(&mut self, card: &SdCard, byte: u8) {
        // §7.3.3. Buffer a complete block and CRC before touching media.
        if self.write.is_empty() {
            let multi = self.stage == Stage::WriteMany;
            if multi && byte == STOP_WRITE {
                card.abort();
                self.stage = Stage::Command;
            } else if byte == if multi { WRITE_MANY } else { START } {
                self.write.push(byte);
            }
            return;
        }
        self.write.push(byte);
        if self.write.len() != BLOCK as usize + 3 {
            return;
        }
        let (data, crc) = self.write[1..].split_at(BLOCK as usize);
        let result = if self.crc_on && crc != crc16(data).to_be_bytes() {
            0x0b // CRC rejected
        } else if card.write_data(data) != Data::Moved {
            0x0d // write error
        } else {
            0x05 // accepted
        };
        self.response.push_back(result);
        self.write.clear();
        if result != 0x05 || card.phase() != Phase::ReceiveData {
            card.abort();
            self.stage = Stage::Command;
        }
    }

    fn dispatch(&mut self, card: &SdCard) {
        if card.phase() == Phase::Inactive {
            return;
        }
        let index = self.command[0] & 0x3f;
        let arg = u32::from_be_bytes(self.command[1..5].try_into().expect("four argument bytes"));
        let idle = u8::from(card.phase() == Phase::Idle);
        // One byte of response latency, also the stuff byte after CMD12.
        self.response.push_back(0xff);
        let check = self.crc_on || matches!(index, cmd::GO_IDLE_STATE | cmd::SEND_IF_COND);
        if self.command[5] & 1 == 0
            || (check && self.command[5] >> 1 != card::crc7(&self.command[..5]))
        {
            self.response.push_back(idle | BAD_CRC);
            return;
        }
        let app = card.peek_status() & card::APP_CMD != 0;
        match index {
            cmd::GO_IDLE_STATE => {
                card.command(index, arg);
                self.stage = Stage::Command;
                self.crc_on = false;
                self.status = 0;
                self.response.push_back(1);
                return;
            }
            READ_OCR if !app => {
                self.response.push_back(idle);
                self.response.extend(card.ocr(idle == 0).to_be_bytes());
                return;
            }
            CRC_ON_OFF if !app => {
                self.crc_on = arg & 1 != 0;
                self.response.push_back(idle);
                return;
            }
            cmd::LOCK_UNLOCK | cmd::SELECT_CARD | cmd::GO_INACTIVE_STATE => {
                self.response.push_back(idle | ILLEGAL);
                return;
            }
            _ => {}
        }
        // SPI ACMD41 carries HCS but no voltage window. Present the card's
        // supported supply range to the shared SD initialization engine.
        let arg = if app && index == cmd::A_SD_SEND_OP_COND {
            (arg & (1 << 30)) | card.ocr(false)
        } else {
            arg
        };
        match card.command(index, arg) {
            Reply::None => self.response.clear(),
            Reply::Long(words) => {
                self.response.extend([0, 0xff]);
                let mut register = [0; 16];
                for (bytes, word) in register.as_chunks_mut::<4>().0.iter_mut().zip(words) {
                    *bytes = word.to_be_bytes();
                }
                self.block(&register);
            }
            Reply::Short { index: 0x3f, .. } => {
                // ACMD41 returns only R1. CMD58 reads the OCR.
                self.response
                    .push_back(u8::from(card.phase() == Phase::Idle));
            }
            Reply::Short { value, .. } if index == cmd::SEND_IF_COND && idle != 0 => {
                self.response.push_back(idle);
                self.response.extend(value.to_be_bytes());
            }
            Reply::Short { value, .. } => {
                let (r1, r2) = status_bits(value);
                self.response.push_back(idle | r1);
                self.status |= r2;
                if index == cmd::SEND_STATUS {
                    self.response.push_back(self.status);
                    self.status = 0;
                }
                self.stage = match card.phase() {
                    Phase::SendingData => Stage::Read,
                    Phase::ReceiveData if index == cmd::WRITE_MULTIPLE_BLOCK => Stage::WriteMany,
                    Phase::ReceiveData => Stage::Write,
                    _ => Stage::Command,
                };
            }
        }
    }

    fn exchange(&mut self, card: &SdCard, byte: u8) -> u8 {
        // A stop command can arrive on MOSI while a multi-block read is
        // driving MISO. Do not fetch another block while collecting CMD12.
        if self.stage == Stage::Read
            && self.command.is_empty()
            && byte == (0x40 | cmd::STOP_TRANSMISSION)
        {
            self.response.clear();
            self.command.push(byte);
            return 0xff;
        }
        if let Some(out) = self.response.pop_front() {
            return out;
        }
        if !self.command.is_empty() {
            self.command.push(byte);
            if self.command.len() == 6 {
                self.dispatch(card);
                self.command.clear();
            }
        } else {
            match self.stage {
                Stage::Command if byte & 0xc0 == 0x40 => self.command.push(byte),
                Stage::Command => {}
                Stage::Read => self.read(card),
                Stage::Write | Stage::WriteMany => self.write_byte(card, byte),
            }
        }
        0xff
    }
}

#[derive(Debug)]
struct Target {
    slot: Arc<slots::Slot>,
    state: Mutex<State>,
}

impl Target {
    fn card(&self) -> Option<Arc<SdCard>> {
        self.slot
            .card()
            .filter(|card| card.bus_mode() == BusMode::Spi)
    }
}

impl SpiSlave for Target {
    fn format(&self) -> Format {
        Format::DEFAULT
    }

    fn select(&self, selected: bool) {
        if !selected {
            let card = self.card();
            let mut state = self.state.lock();
            if let Some(card) = card.filter(|card| state.matches(card)) {
                state.deselect(&card);
            } else {
                *state = State::default();
            }
        }
    }

    fn transfer(&self, mosi: u32) -> u32 {
        let card = self.card();
        let mut state = self.state.lock();
        let Some(card) = card else {
            *state = State::default();
            return 0xff;
        };
        if !state.matches(&card) {
            *state = State::default();
        }
        state.owner.get_or_insert_with(|| Arc::downgrade(&card));
        u32::from(state.exchange(&card, mosi as u8))
    }

    fn peek(&self) -> u32 {
        let card = self.card();
        let state = self.state.lock();
        card.filter(|card| state.matches(card))
            .and_then(|_| state.response.front().copied())
            .map_or(0xff, u32::from)
    }
}

/// A transactional SPI target for cards configured with `mode = "spi"`.
#[derive(Debug)]
pub struct SdSpi {
    target: Arc<Target>,
}

impl SdSpi {
    /// Attach to the named SPI bus and card slot.
    ///
    /// # Errors
    ///
    /// Invalid properties, a duplicate chip select, or a host object conflict.
    pub fn new(props: &Props) -> Result<Self> {
        let mut r = props.reader();
        let bus = r.require_str("bus")?;
        let cs = r.or_range("cs", 0u64, 0..=(MAX_CHIP_SELECTS as u64 - 1))?;
        let slot = r.or_str("slot", DEFAULT_SLOT)?;
        r.finish()?;
        let target = Arc::new(Target {
            slot: slots::attach(props, slot)?,
            // After SPI's shifter and the socket, before SdCard's DEVICE lock.
            state: Mutex::with_rank(LockRank::new(0x4e00), State::default()),
        });
        buses::attach(props, bus)?.attach(ChipSelect(cs as u8), target.clone())?;
        Ok(Self { target })
    }
}

impl Device for SdSpi {
    fn class(&self) -> &'static DeviceClass {
        &CLASS
    }

    fn realize(&self, _ctx: &mut RealizeCtx<'_>) -> Result<()> {
        Ok(())
    }

    fn reset(&self, _kind: ResetKind) {
        self.target.select(false);
        *self.target.state.lock() = State::default();
    }

    fn save(&self, w: &mut ChunkWriter<'_>) -> Result<()> {
        let card = self.target.card();
        let mut current = self.target.state.lock();
        let mut empty = State::default();
        let state = if card.is_some_and(|card| current.matches(&card)) {
            &mut *current
        } else {
            &mut empty
        };
        w.write_u8(state.stage as u8)?;
        w.write_bool(state.crc_on)?;
        w.write_u8(state.status)?;
        w.write_bytes(&state.command)?;
        w.write_bytes(state.response.make_contiguous())?;
        w.write_bytes(&state.write)
    }

    fn load(&self, r: &mut ChunkReader<'_>) -> Result<()> {
        let stage = match r.read_u8()? {
            0 => Stage::Command,
            1 => Stage::Read,
            2 => Stage::Write,
            3 => Stage::WriteMany,
            _ => return Err(Error::State(String::from("invalid SD SPI transfer stage"))),
        };
        let crc_on = r.read_bool()?;
        let status = r.read_u8()?;
        let command = r.read_bytes()?;
        let response = r.read_bytes()?;
        let write = r.read_bytes()?;
        if command.len() > 5
            || response.len() > BLOCK as usize + 3
            || write.len() > BLOCK as usize + 2
            || (!write.is_empty() && !matches!(stage, Stage::Write | Stage::WriteMany))
        {
            return Err(Error::State(String::from("invalid SD SPI buffers")));
        }
        *self.target.state.lock() = State {
            owner: None,
            stage,
            crc_on,
            status,
            command: command.to_vec(),
            response: response.iter().copied().collect(),
            write: write.to_vec(),
        };
        Ok(())
    }
}

impl Instance for SdSpi {}

/// The `sd.spi` device class.
pub static CLASS: DeviceClass = DeviceClass {
    name: CLASS_NAME,
    version: 1,
    summary: "SD card socket on a transactional SPI bus",
    properties: &[
        PropertySpec {
            name: "bus",
            kind: ValueKind::Str,
            required: true,
            summary: "SPI bus name",
        },
        PropertySpec {
            name: "cs",
            kind: ValueKind::Uint,
            required: false,
            summary: "chip select (default 0)",
        },
        PropertySpec {
            name: "slot",
            kind: ValueKind::Str,
            required: false,
            summary: "SD card slot (default sd0)",
        },
    ],
    construct: |props| Ok(Box::new(SdSpi::new(props)?)),
};

/// Register the SPI target.
///
/// # Errors
///
/// Returns an error for a duplicate class name.
pub fn register(registry: &mut rsemu_core::Registry) -> Result<()> {
    registry.add(&CLASS)
}

/// Bind the SPI target for machine construction.
///
/// # Errors
///
/// Returns an error for a duplicate binding.
pub fn bind(bindings: &mut rsemu_core::machine::Bindings) -> Result<()> {
    bindings.bind(CLASS_NAME, |props| Ok(Arc::new(SdSpi::new(props)?)))
}

/// Properties accepted by the SPI target.
#[must_use]
pub fn schema() -> ClassSchema {
    ClassSchema::new(CLASS_NAME)
        .prop(PropSchema::new("bus", ValueKind::Str).required())
        .prop(PropSchema::new("cs", ValueKind::Uint).range(0, MAX_CHIP_SELECTS as u64 - 1))
        .prop(PropSchema::new("slot", ValueKind::Str))
}

#[cfg(test)]
mod tests;
