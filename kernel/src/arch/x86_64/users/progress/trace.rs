//! Bounded single-writer trace. No UART access on the timed path.
use super::now;
use crate::serial;
pub use crate::serial::exit;

#[derive(Clone, Copy)]
struct Record {
    seq: u16,
    ns: u64,
    value: u64,
    label: &'static [u8],
}
const EMPTY: Record = Record {
    seq: 0,
    ns: 0,
    value: 0,
    label: b"",
};
struct Log {
    seq: u16,
    ticks: [Record; 128],
    events: [Record; 256],
    nt: usize,
    ne: usize,
}
static mut LOG: Log = Log {
    seq: 0,
    ticks: [EMPTY; 128],
    events: [EMPTY; 256],
    nt: 0,
    ne: 0,
};

pub fn emit(label: &'static [u8]) {
    record(label, 0, now())
}

pub fn record(label: &'static [u8], value: u64, ns: u64) {
    let ptr = &raw mut LOG;
    // SAFETY: Only the masked BSP dispatch path records. All exceptional
    // entries are terminal. Flush never calls back into the recorder.
    let log = unsafe { &mut *ptr };
    log.seq += 1;
    let item = Record {
        seq: log.seq,
        ns,
        value,
        label,
    };
    let (slot, count) = if label == b"KRS_TICK\n" {
        (log.ticks.get_mut(log.nt), &mut log.nt)
    } else {
        (log.events.get_mut(log.ne), &mut log.ne)
    };
    *slot.unwrap_or_else(|| exit(0x12)) = item;
    *count += 1;
}

fn hex(mut value: u64, bytes: &mut [u8]) {
    for b in bytes.iter_mut().rev() {
        *b = b"0123456789abcdef"[(value & 15) as usize];
        value >>= 4;
    }
}

pub fn finish() -> ! {
    let ptr = &raw const LOG;
    // SAFETY: IF remains clear, no more task dispatch or recording.
    let log = unsafe { &*ptr };
    for item in log.ticks[..log.nt].iter().chain(&log.events[..log.ne]) {
        let mut header = [b' '; 39];
        hex(item.seq as u64, &mut header[..4]);
        hex(item.ns, &mut header[5..21]);
        hex(item.value, &mut header[22..38]);
        serial::emit(&header);
        serial::emit(item.label);
    }
    serial::emit(b"KRS_BOOT_OK\n");
    exit(0x10)
}
