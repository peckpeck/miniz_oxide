use crate::inflate::inflate_flags::TINFL_FLAG_HAS_MORE_INPUT;
use crate::inflate::inflate_flags::TINFL_FLAG_IGNORE_ADLER32;
use crate::DataFormat;
use crate::inflate::core::{decompress, DecompressorOxide};
use crate::inflate::core::inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER;
use crate::inflate::TINFLStatus;

/// A struct that compbines a decompressor with extra data for streaming decompression.
///
/// Be careful on memory constrained devices, this structure occupies 42KiB on stack
#[derive(Clone)]
pub struct InflateIterator<I: Iterator> {
    /// Inner decompressor struct
    decompressor: DecompressorOxide,
    /// Buffer for input bytes
    input_buffer: [u8; 8],
    /// Input bytes not read by last dcompression step
    input_bytes: usize,
    /// Buffer of output bytes
    buffer: [u8; 1<<15],
    /// Where in the buffer are the starting output bytes
    buffer_pos: usize,
    /// Number of bytes that have not yet been read by the output iterator
    bytes_available: usize,
    /// Source iterator
    from_iterator: I,
    /// decompression flags
    flags: u32,
    /// true if decompressor still has data in its internal buffer
    hidden_bytes: bool,
}

pub trait InflateIter : Iterator<Item=u8> + Sized {
    fn inflate(self, data_format: DataFormat) -> InflateIterator<Self>;
}

impl<I: Iterator<Item=u8>> InflateIter for I {
    fn inflate(self, data_format: DataFormat) -> InflateIterator<Self> {
        let flags = match data_format {
            DataFormat::Zlib => TINFL_FLAG_HAS_MORE_INPUT | TINFL_FLAG_PARSE_ZLIB_HEADER,
            DataFormat::ZLibIgnoreChecksum => TINFL_FLAG_HAS_MORE_INPUT | TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_IGNORE_ADLER32,
            DataFormat::Raw => TINFL_FLAG_HAS_MORE_INPUT,
        };
        InflateIterator {
            decompressor: DecompressorOxide::new(),
            input_buffer: [0; 8],
            input_bytes: 0,
            buffer: [0; 1<<15],
            buffer_pos: 0,
            bytes_available: 0,
            from_iterator: self,
            flags,
            hidden_bytes: false,
        }
    }
}

impl<I: Iterator<Item=u8>> Iterator for InflateIterator<I> {
    type Item = u8;
    fn next(&mut self) -> Option<<Self as Iterator>::Item> {
        if self.bytes_available == 0 {
            loop {
                let status = self.get_bytes();
                // error is treated as end of data, since there is no error management in iterators
                if (status as i32) < 0 {
                    return None;
                }
                // we have some bytes, use them
                if self.bytes_available != 0 {
                    break;
                }
                // if done, we reached end of input, stop
                if status == TINFLStatus::Done {
                    return None;
                }
                // In other cases loop again with new data
            }
        }
        // get one byte and update counters
        let byte = self.buffer[self.buffer_pos];
        self.buffer_pos += 1;
        self.bytes_available -= 1;
        if self.buffer_pos == 1<<15 {
            self.buffer_pos = 0;
        }
        Some(byte)
    }
}

impl<I: Iterator<Item=u8>> InflateIterator<I> {
    fn get_bytes(&mut self) -> TINFLStatus {
        // try to read at least 8 bytes for optimization reasons
        for i in self.input_bytes .. 8 {
            match self.from_iterator.next() {
                None => { self.input_bytes = i; break },
                Some(byte) => { self.input_buffer[i] = byte; self.input_bytes = i+1 },
            }
        }
        if self.input_bytes == 0 && !self.hidden_bytes {
            return TINFLStatus::Done;
        }

        let (status, in_count, out_count) = decompress(&mut self.decompressor,
                                                       &self.input_buffer[0..self.input_bytes],
                                                       &mut self.buffer,
                                                       self.buffer_pos,
                                                       self.flags
        );
        if status == TINFLStatus::HasMoreOutput {
            self.hidden_bytes = true;
        }
        // if some input bytes remain, move them to the beginning of input buffer
        for i in in_count..self.input_bytes {
            self.input_buffer[i-in_count] = self.input_buffer[i];
        }
        self.input_bytes -= in_count;
        self.bytes_available += out_count;
        status
    }
}

#[cfg(all(test, feature = "with-alloc"))]
mod test {
    use alloc::vec;
    use super::*;

    #[test]
    fn test_iterator() {
        let encoded = [
            120u8, 156, 243, 72, 205, 201, 201, 215, 81, 168, 202, 201, 76, 82, 4, 0, 27, 101, 4,
            19,
        ];
        let result = encoded.into_iter()
            .inflate(DataFormat::Zlib)
            .collect::<vec::Vec<u8>>();
        assert_eq!(result, b"Hello, zlib!");
    }
}