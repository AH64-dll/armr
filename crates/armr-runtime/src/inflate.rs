//! Host side of a guest's statically linked zlib `inflate`. Emulated, that
//! function dominates resource loading, so a game profile can redirect it
//! here. The guest's `z_stream` is read and updated exactly as zlib would.
use crate::Host;
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

const OK: i32 = 0;
const STREAM_END: i32 = 1;
pub const STREAM_ERROR: i32 = -2;
const DATA_ERROR: i32 = -3;
const BUFFER_ERROR: i32 = -5;
/// Largest buffer a guest may offer in one call.
const TRANSFER: u32 = 256 << 20;

/// Decoders by the address of the guest's internal zlib state, which is
/// unique per `inflateInit`. None: that stream has ended.
#[derive(Default)]
pub struct Streams(Mutex<HashMap<u64, Option<Box<InflateState>>>>);

/// The LP64 `z_stream` fields this uses.
struct Fields([u8; 64]);
impl Fields {
    fn u64(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap_or_default())
    }
    fn u32(&self, at: usize) -> u32 {
        self.u64(at) as u32
    }
}
const NEXT_IN: usize = 0;
const AVAIL_IN: usize = 8;
const TOTAL_IN: usize = 16;
const NEXT_OUT: usize = 24;
const AVAIL_OUT: usize = 32;
const TOTAL_OUT: usize = 40;
const STATE: usize = 56;

impl Streams {
    /// `inflate(z_stream *stream, int flush)`.
    pub fn inflate(&self, host: &Host, stream: u64) -> i32 {
        let mut fields = Fields([0; 64]);
        if stream == 0 || !host.read(stream, &mut fields.0) {
            return STREAM_ERROR;
        }
        let (avail_in, avail_out) = (fields.u32(AVAIL_IN), fields.u32(AVAIL_OUT));
        if avail_in > TRANSFER || avail_out > TRANSFER {
            return BUFFER_ERROR;
        }
        let key = match fields.u64(STATE) {
            0 => stream,
            state => state,
        };
        let mut input = vec![0; avail_in as usize];
        if !host.read(fields.u64(NEXT_IN), &mut input) {
            return STREAM_ERROR;
        }
        let mut output = vec![0; avail_out as usize];
        let mut streams = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let fresh = || Some(InflateState::new_boxed(DataFormat::Zlib));
        let decoder = streams.entry(key).or_insert_with(fresh);
        // No progress yet: a new stream, or one after inflateReset.
        if fields.u64(TOTAL_IN) == 0 && fields.u64(TOTAL_OUT) == 0 {
            *decoder = fresh();
        }
        // What follows a finished stream belongs to the guest.
        let Some(state) = decoder else {
            return STREAM_END;
        };
        let result = inflate(state, &input, &mut output, MZFlush::None);
        let (consumed, produced) = (result.bytes_consumed, result.bytes_written);
        let status = match result.status {
            Ok(MZStatus::StreamEnd) => {
                *decoder = None;
                STREAM_END
            }
            Err(MZError::Data) => DATA_ERROR,
            Ok(_) | Err(MZError::Buf) if consumed + produced > 0 => OK,
            Ok(_) | Err(MZError::Buf) => BUFFER_ERROR,
            Err(_) => STREAM_ERROR,
        };
        drop(streams);
        if status == DATA_ERROR {
            crate::log(&format!(
                "ISOMR_INFLATE data error key={key:x} total_in={} total_out={}",
                fields.u64(TOTAL_IN),
                fields.u64(TOTAL_OUT)
            ));
        }
        let moved = |at, by: usize| fields.u64(at).wrapping_add(by as u64);
        let stored = host.write(fields.u64(NEXT_OUT), &output[..produced])
            && host.write_u64(stream + NEXT_IN as u64, moved(NEXT_IN, consumed))
            && host.write_u32(stream + AVAIL_IN as u64, avail_in - consumed as u32)
            && host.write_u64(stream + TOTAL_IN as u64, moved(TOTAL_IN, consumed))
            && host.write_u64(stream + NEXT_OUT as u64, moved(NEXT_OUT, produced))
            && host.write_u32(stream + AVAIL_OUT as u64, avail_out - produced as u32)
            && host.write_u64(stream + TOTAL_OUT as u64, moved(TOTAL_OUT, produced));
        if stored {
            status
        } else {
            STREAM_ERROR
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{Guest, Rng};

    /// Runs a guest that offers its input and output in random pieces.
    fn run(guest: &Guest, streams: &Streams, packed: &[u8], rng: &mut Rng) -> (Vec<u8>, i32) {
        let (stream, input, out) = (guest.data, guest.data + 256, guest.data + 4096);
        guest.write(stream, &[0; 64]);
        guest.write(stream + STATE as u64, &0xabcdu64.to_le_bytes());
        let (mut unpacked, mut at) = (Vec::new(), 0);
        loop {
            let offer = (packed.len() - at).min(1 + rng.below(300) as usize);
            let room = 1 + rng.below(500) as u32;
            guest.write(input, &packed[at..at + offer]);
            guest.write(stream, &input.to_le_bytes());
            guest.write(stream + 8, &(offer as u32).to_le_bytes());
            guest.write(stream + 24, &out.to_le_bytes());
            guest.write(stream + 32, &room.to_le_bytes());
            let status = streams.inflate(&guest.runtime.host, stream);
            let field = |o| u32::from_le_bytes(guest.bytes(stream + o, 4).try_into().unwrap());
            at += offer - field(8) as usize;
            unpacked.extend(guest.bytes(out, u64::from(room - field(32))));
            assert_eq!(u64::from(field(16)), at as u64);
            assert_eq!(u64::from(field(40)), unpacked.len() as u64);
            if status == OK || (status == BUFFER_ERROR && at < packed.len()) {
                continue;
            }
            return (unpacked, status);
        }
    }
    #[test]
    fn streams_in_pieces_reset_and_end() {
        let (guest, streams, mut rng) = (Guest::new(), Streams::default(), Rng(1));
        for round in 0..200u64 {
            let text: Vec<u8> = (0..rng.below(6000))
                .map(|i| {
                    if rng.below(3) == 0 {
                        rng.below(256) as u8
                    } else {
                        (i % 7) as u8
                    }
                })
                .collect();
            let mut packed = miniz_oxide::deflate::compress_to_vec_zlib(&text, (round % 10) as u8);
            let length = packed.len();
            packed.extend(b"next");
            assert_eq!(run(&guest, &streams, &packed, &mut rng), (text, STREAM_END));
            // The bytes after the stream are left to the guest.
            let used = guest.bytes(guest.data + 16, 8);
            assert_eq!(used, (length as u64).to_le_bytes());
            assert_eq!(streams.inflate(&guest.runtime.host, guest.data), STREAM_END);
        }
        assert_eq!(run(&guest, &streams, b"not zlib", &mut rng).1, DATA_ERROR);
        assert_eq!(streams.inflate(&guest.runtime.host, 0), STREAM_ERROR);
    }
}
