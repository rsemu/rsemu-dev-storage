//! Drive both ends through SpiBus with a separate sd.card in the named slot.

use super::*;
use crate::sd::CardDevice;
use alloc::vec;
use rsemu_bus::spi::SpiBus;
use rsemu_core::dev::medium;
use rsemu_core::hosts::HostObjects;
use rsemu_core::props::Value;
use rsemu_core::state::{MachineShape, Migrations, StateReader, StateWriter};

const CS: ChipSelect = ChipSelect(2);
const SIZE: u64 = 512 * 1024;

struct Fixture {
    bus: Arc<SpiBus>,
    reader: SdSpi,
    media: CardDevice,
}

fn build(card: Props) -> Fixture {
    let hosts = Arc::new(HostObjects::new());
    let props = Props::new()
        .with("bus", Value::from("spi0"))
        .with("cs", Value::Uint(u64::from(CS.0)))
        .with_hosts(hosts.clone());
    let reader = SdSpi::new(&props).unwrap();
    let media = CardDevice::new(
        &card
            .with("mode", Value::from("spi"))
            .with_hosts(hosts.clone()),
    )
    .unwrap();
    let bus = buses::open(&hosts, "spi0").unwrap();
    assert_eq!(bus.check_format(Format::DEFAULT), None);
    Fixture { bus, reader, media }
}

fn fixture(high: bool) -> Fixture {
    build(
        Props::new()
            .with("size", Value::Size(SIZE))
            .with("high-capacity", Value::Bool(high)),
    )
}

fn packet(index: u8, arg: u32) -> [u8; 6] {
    let mut bytes = [0u8; 6];
    bytes[0] = index | 0x40;
    bytes[1..5].copy_from_slice(&arg.to_be_bytes());
    bytes[5] = card::crc7(&bytes[..5]) << 1 | 1;
    bytes
}

impl Fixture {
    fn x(&self, byte: u8) -> u8 {
        self.bus.transfer(u32::from(byte)) as u8
    }

    fn put(&self, bytes: &[u8]) {
        for &byte in bytes {
            assert_eq!(self.x(byte), 0xff);
        }
    }

    fn get(&self, count: usize) -> Vec<u8> {
        (0..count).map(|_| self.x(0xff)).collect()
    }

    fn response(&self) -> u8 {
        for _ in 0..8 {
            let byte = self.x(0xff);
            if byte != 0xff {
                return byte;
            }
        }
        panic!("SD SPI response timeout");
    }

    fn begin(&self, index: u8, arg: u32) -> u8 {
        self.bus.select(Some(CS));
        self.put(&packet(index, arg));
        self.response()
    }

    fn command(&self, index: u8, arg: u32) -> u8 {
        let result = self.begin(index, arg);
        self.bus.select(None);
        result
    }

    fn init(&self, high: bool) {
        self.put(&[0xff; 10]); // 80 clocks with CS high
        assert_eq!(packet(0, 0), [0x40, 0, 0, 0, 0, 0x95]);
        assert_eq!(self.command(0, 0), 1);
        assert_eq!(self.begin(58, 0), 1);
        assert_eq!(self.get(4), [0, 0xff, 0x80, 0]);
        self.bus.select(None);
        assert_eq!(packet(8, 0x1aa), [0x48, 0, 0, 1, 0xaa, 0x87]);
        assert_eq!(self.begin(8, 0x1aa), 1);
        assert_eq!(self.get(4), [0, 0, 1, 0xaa]);
        self.bus.select(None);
        assert_eq!(self.command(55, 0), 1);
        assert_eq!(self.command(41, if high { 1 << 30 } else { 0 }), 0);
        assert_eq!(self.begin(58, 0), 0);
        assert_eq!(self.get(4), [if high { 0xc0 } else { 0x80 }, 0xff, 0x80, 0]);
        self.bus.select(None);
        assert_eq!(self.command(16, 512), 0);
    }

    fn data(&self, len: usize) -> Vec<u8> {
        assert_eq!(self.response(), 0xfe);
        let bytes = self.get(len);
        assert_eq!(self.get(2), crc16(&bytes).to_be_bytes());
        bytes
    }

    fn program(&self, token: u8, bytes: &[u8]) {
        self.put(&[token]);
        self.put(bytes);
        self.put(&crc16(bytes).to_be_bytes());
        assert_eq!(self.response() & 0x1f, 0x05);
        assert_eq!(self.x(0xff), 0xff);
    }

    fn snapshot(&self) -> Vec<u8> {
        let mut shape = MachineShape::new();
        shape.add_device("reader", CLASS.name).unwrap();
        shape.add_device("media", card::CLASS.name).unwrap();
        let mut w = StateWriter::new(shape);
        self.reader
            .save(&mut w.chunk("reader", CLASS.name, CLASS.version).unwrap())
            .unwrap();
        self.media
            .save(
                &mut w
                    .chunk("media", card::CLASS.name, card::CLASS.version)
                    .unwrap(),
            )
            .unwrap();
        w.to_vec().unwrap()
    }

    fn restore(&self, bytes: &[u8]) {
        let r = StateReader::new(bytes).unwrap();
        let c = r
            .load("reader", CLASS.name, CLASS.version, &Migrations::new())
            .unwrap();
        self.reader.load(&mut c.reader()).unwrap();
        let c = r
            .load(
                "media",
                card::CLASS.name,
                card::CLASS.version,
                &Migrations::new(),
            )
            .unwrap();
        self.media.load(&mut c.reader()).unwrap();
        // A restoring SPI master re-establishes its line without an edge.
        self.bus.restore_select(Some(CS));
    }
}

#[test]
fn a_card_can_be_inserted_in_an_empty_drive_and_swapped_mid_read() {
    let f = build(Props::new().with("drive", Value::from("sd")));
    f.bus.select(Some(CS));
    f.put(&packet(0, 0));
    assert_eq!(f.get(12), [0xff; 12]);
    f.bus.select(None);
    let door = f.media.media();
    door.insert("card", medium::from_bytes(&[0x55; 4096]), false)
        .unwrap();
    f.init(false);
    assert_eq!(f.begin(17, 0), 0);
    assert_eq!(f.response(), 0xfe);
    assert_eq!(f.get(3), [0x55; 3]);
    door.insert("card", medium::from_bytes(&[0xaa; 4096]), false)
        .unwrap();
    assert_eq!(f.bus.peek(), 0xff);
    assert_eq!(f.x(0xff), 0xff);
    f.bus.select(None);
    f.init(false);
    assert_eq!(f.begin(17, 0), 0);
    assert_eq!(f.data(512), [0xaa; 512]);
    door.eject("card").unwrap();
    assert_eq!(f.x(0xff), 0xff);
}

#[test]
fn sdsc_and_sdhc_address_different_units_and_return_register_blocks() {
    for high in [false, true] {
        let f = fixture(high);
        f.init(high);
        let card = f.media.card();
        assert_eq!(f.begin(9, 0), 0);
        assert_eq!(f.data(16), card.identity().csd);
        f.bus.select(None);
        assert_eq!(f.begin(10, 0), 0);
        assert_eq!(f.data(16), card.identity().cid);
        f.bus.select(None);
        assert_eq!(f.command(55, 0), 0);
        assert_eq!(f.begin(51, 0), 0);
        assert_eq!(f.data(8), card.identity().scr);
        f.bus.select(None);
        assert_eq!(f.command(55, 0), 0);
        assert_eq!(f.begin(13, 0), 0);
        assert_eq!(f.x(0xff), 0);
        assert_eq!(f.data(64).len(), 64);
        f.bus.select(None);
        let addr = if high { 3 } else { 3 * 512 };
        let payload: Vec<_> = (0u16..512).map(|x| x as u8).collect();
        assert_eq!(f.begin(24, addr), 0);
        f.program(0xfe, &payload);
        f.bus.select(None);
        let mut actual = [0; 512];
        card.read_media(3 * 512, &mut actual).unwrap();
        assert_eq!(actual.as_slice(), payload);
        assert_eq!(f.begin(17, addr), 0);
        assert_eq!(f.data(512), payload);
        f.bus.select(None);
        assert_eq!(f.begin(13, 0), 0);
        assert_eq!(f.x(0xff), 0);
        f.bus.select(None);
        if !high {
            assert_eq!(f.command(16, 64), 0);
            assert_eq!(f.begin(17, addr), 0);
            assert_eq!(f.data(64), payload[..64]);
        }
    }
}

#[test]
fn multi_block_tokens_advance_and_stop_at_block_boundaries() {
    let f = fixture(true);
    f.init(true);
    assert_eq!(f.command(55, 0), 0);
    assert_eq!(f.command(23, 1), 0); // pre-erase hint does not limit CMD25
    assert_eq!(f.begin(25, 7), 0);
    f.program(0xfc, &[0x45; 512]);
    f.program(0xfc, &[0x6c; 512]);
    f.put(&[0xfd, 0xff]);
    assert_eq!(f.media.card().phase(), Phase::Transfer);
    f.bus.select(None);
    assert_eq!(f.begin(18, 7), 0);
    assert_eq!(f.data(512), [0x45; 512]);
    assert_eq!(f.data(512), [0x6c; 512]);
    f.put(&packet(12, 0));
    assert_eq!(f.get(3), [0xff, 0, 0xff]);
    f.bus.select(None);
    assert_eq!(f.media.card().phase(), Phase::Transfer);
}

#[test]
fn crc_errors_and_short_transfers_do_not_commit() {
    let f = fixture(true);
    f.bus.select(Some(CS));
    f.put(&[0x40, 0, 0, 0, 0, 1]);
    assert_eq!(f.response(), 0x09);
    f.bus.select(None);
    f.init(true);
    assert_eq!(crc16(&[0xff; 512]), 0x7fa1); // Physical Layer §4.5.2 example
    assert_eq!(f.command(59, 1), 0);
    f.bus.select(Some(CS));
    let mut bad = packet(17, 0);
    bad[5] ^= 2;
    f.put(&bad);
    assert_eq!(f.response(), 8);
    f.bus.select(None);
    f.media.card().write_media(0, &[0x99; 512]).unwrap();
    assert_eq!(f.begin(24, 0), 0);
    f.put(&[0xfe]);
    f.put(&[0xff; 512]);
    f.put(&[0; 2]);
    assert_eq!(f.response() & 0x1f, 0x0b);
    f.bus.select(None);
    assert_eq!(f.begin(24, 0), 0);
    f.put(&[0xfe; 200]);
    f.bus.select(None);
    assert_eq!(f.begin(17, 0), 0);
    assert_eq!(f.data(512), [0x99; 512]);
    f.bus.select(None);
    assert_eq!(f.command(59, 0), 0);
    f.bus.select(Some(CS));
    f.put(&bad);
    assert_eq!(f.response(), 0);
    assert_eq!(f.data(512), [0x99; 512]);
}

#[test]
fn errors_are_translated_and_reported_by_status() {
    let f = build(
        Props::new()
            .with("size", Value::Size(SIZE))
            .with("readonly", Value::Bool(true)),
    );
    f.init(false);
    assert_eq!(f.command(5, 0), 4);
    assert_eq!(f.command(17, 1), 0x20, "not aligned");
    assert_eq!(f.command(17, SIZE as u32), 0x40);
    assert_eq!(f.command(24, 0), 0x40);
    assert_eq!(f.begin(13, 0), 0);
    assert_eq!(f.x(0xff), 0xa0, "out of range and write protected");
    f.bus.select(None);
    assert_eq!(f.begin(13, 0), 0);
    assert_eq!(f.x(0xff), 0, "status has cleared");
}

#[test]
fn restore_resumes_commands_reads_and_writes_without_replaying_bytes() {
    let f = fixture(true);
    f.init(true);
    assert_eq!(f.command(59, 1), 0);
    f.bus.select(Some(CS));
    let command = packet(24, 2);
    f.put(&command[..4]);
    let bytes = f.snapshot();
    let g = fixture(true);
    g.restore(&bytes);
    g.put(&command[4..]);
    assert_eq!(g.response(), 0);
    g.put(&[0xfe]);
    let block: Vec<_> = (0u16..512).map(|n| (n >> 2) as u8).collect();
    g.put(&block[..211]);
    let bytes = g.snapshot();
    let h = fixture(true);
    h.restore(&bytes);
    assert_eq!(h.snapshot(), bytes);
    h.put(&block[211..]);
    h.put(&crc16(&block).to_be_bytes());
    assert_eq!(h.response(), 5);
    h.bus.select(None);
    assert_eq!(h.begin(17, 2), 0);
    assert_eq!(h.response(), 0xfe);
    assert_eq!(h.get(121), block[..121]);
    let bytes = h.snapshot();
    let restored = fixture(true);
    restored.restore(&bytes);
    assert_eq!(restored.bus.peek(), u32::from(block[121]));
    assert_eq!(restored.bus.peek(), u32::from(block[121]));
    assert_eq!(restored.get(391), block[121..]);
    assert_eq!(restored.get(2), crc16(&block).to_be_bytes());
    assert_eq!(restored.get(2), vec![0xff; 2]);
}

#[test]
fn the_catalog_exposes_both_devices_and_a_supplied_drive_wins_over_blank_media() {
    let mut catalog = rsemu_core::machine::Catalog::new();
    crate::register(&mut catalog).unwrap();
    for name in ["sd.card", "sd.spi"] {
        assert!(catalog.registry().get(name).is_some());
    }
    let hosts = Arc::new(HostObjects::new());
    medium::install(&hosts, "sd", medium::from_bytes(&[0x31; 4096])).unwrap();
    let media = CardDevice::new(
        &Props::new()
            .with("drive", Value::from("sd"))
            .with("size", Value::Size(SIZE))
            .with("mode", Value::from("spi"))
            .with_hosts(hosts.clone()),
    )
    .unwrap();
    let props = Props::new()
        .with("bus", Value::from("spi0"))
        .with("cs", Value::Uint(u64::from(CS.0)))
        .with_hosts(hosts.clone());
    let reader = SdSpi::new(&props).unwrap();
    assert!(SdSpi::new(&props).is_err(), "CS occupied");
    let f = Fixture {
        bus: buses::open(&hosts, "spi0").unwrap(),
        reader,
        media,
    };
    assert_eq!(f.media.card().identity().capacity, 4096);
    f.init(false);
    assert_eq!(f.begin(17, 512), 0);
    assert_eq!(f.data(512), [0x31; 512]);
}

#[test]
fn an_incompatible_high_capacity_request_leaves_the_card_inactive() {
    let f = fixture(true);
    assert_eq!(f.command(0, 0), 1);
    assert_eq!(f.command(55, 0), 1);
    f.bus.select(Some(CS));
    f.put(&packet(41, 0));
    assert_eq!(f.get(8), [0xff; 8]);
    assert_eq!(f.media.card().phase(), Phase::Inactive);
    f.put(&packet(58, 0));
    assert_eq!(f.get(8), [0xff; 8]);
    f.bus.select(None);
    Device::reset(&f.reader, ResetKind::Cold);
    Device::reset(&f.media, ResetKind::Cold);
    f.init(true);
}
