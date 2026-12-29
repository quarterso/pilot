//! A file that is read from the front, a piece at a time, so that it can be larger than the memory. What is not needed is
//! passed over and never read.

use std::io::{BufReader, Error, ErrorKind, Read, Seek, SeekFrom};

use crate::crc::crc32;

/// The most bytes that are taken as one piece: a part of a recording, or a record of it.
pub const PIECE: u64 = 2 << 30;

/// Why it did not go on.
#[derive(Debug, PartialEq)]
pub enum Stop {
    /// The file ends before the piece does.
    Cut,
    /// The piece could not be read, and why.
    Failed(String),
}

fn failed(e: Error) -> Stop {
    Stop::Failed(if e.kind() == ErrorKind::UnexpectedEof { "the file became shorter while it was read".into() } else { format!("it could not be read: {e}") })
}

pub struct Tape<R> {
    from: BufReader<R>,
    size: u64,
    at: u64,
}

impl<R: Read + Seek> Tape<R> {
    /// The whole of it, from its first byte on. Its size is the one that it has now.
    pub fn new(mut from: R) -> Result<Tape<R>, Stop> {
        let size = from.seek(SeekFrom::End(0)).map_err(failed)?;
        from.seek(SeekFrom::Start(0)).map_err(failed)?;
        Ok(Tape { from: BufReader::with_capacity(256 << 10, from), size, at: 0 })
    }

    pub fn at(&self) -> u64 {
        self.at
    }

    pub fn left(&self) -> u64 {
        self.size - self.at
    }

    /// Where the next `n` bytes end. A length that is written in a file is a claim, and a seek behind the end of a file does
    /// not fail: so every length comes through here before it is used.
    pub fn end_of(&self, n: u64) -> Result<u64, Stop> {
        self.at.checked_add(n).filter(|e| *e <= self.size).ok_or(Stop::Cut)
    }

    /// The next `n` bytes, in `room`.
    pub fn take<'b>(&mut self, n: u64, room: &'b mut Vec<u8>) -> Result<&'b [u8], Stop> {
        let end = self.end_of(n)?;
        let many = || Stop::Failed(format!("a piece of it has {n} bytes, and there is no memory for them"));
        let long = usize::try_from(n).map_err(|_| many())?;
        room.clear();
        room.try_reserve(long).map_err(|_| many())?;
        room.resize(long, 0);
        self.from.read_exact(room).map_err(failed)?;
        self.at = end;
        Ok(&room[..])
    }

    pub fn u32(&mut self, room: &mut Vec<u8>) -> Result<u32, Stop> {
        let b = self.take(4, room)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Goes to a place in the file, forward or back. What lies between is not read.
    pub fn go(&mut self, to: u64) -> Result<(), Stop> {
        let way = i64::try_from(i128::from(to) - i128::from(self.at)).map_err(|_| Stop::Cut)?;
        if to > self.size {
            return Err(Stop::Cut);
        }
        if way != 0 {
            self.from.seek_relative(way).map_err(failed)?;
            self.at = to;
        }
        Ok(())
    }

    /// The checksum of the next `n` bytes.
    pub fn sum(&mut self, mut n: u64) -> Result<u32, Stop> {
        let (mut room, mut sum) = (vec![], 0);
        while n > 0 {
            let piece = n.min(1 << 20);
            sum = crc32(sum, self.take(piece, &mut room)?);
            n -= piece;
        }
        Ok(sum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn it_reads_and_passes_over_and_knows_its_end() {
        let all: Vec<u8> = (0..=255).cycle().take(700_000).collect();
        let mut t = Tape::new(Cursor::new(&all[..])).ok().unwrap();
        let mut room = vec![];
        assert_eq!(t.take(3, &mut room), Ok(&[0u8, 1, 2][..]));
        // Past what the buffer holds, and back. 600000 = 2343 * 256 + 192.
        t.go(600_000).unwrap();
        assert_eq!((t.take(2, &mut room), t.at(), t.left()), (Ok(&[192u8, 193][..]), 600_002, 99_998));
        t.go(1).unwrap();
        assert_eq!(t.u32(&mut vec![]), Ok(u32::from_le_bytes([1, 2, 3, 4])));
        t.go(0).unwrap();
        assert_eq!((t.sum(700_000), t.left()), (Ok(crc32(0, &all)), 0));
        // A length that the file does not have gives nothing, and the place stays.
        t.go(699_999).unwrap();
        assert_eq!((t.take(2, &mut room), t.go(700_001), t.end_of(u64::MAX), t.at()), (Err(Stop::Cut), Err(Stop::Cut), Err(Stop::Cut), 699_999));
    }
}
