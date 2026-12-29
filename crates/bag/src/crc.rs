//! CRC-32 as an MCAP file writes it: the one of zlib and of PNG, with the polynomial 0x04C11DB7 and its bits turned around.

/// The polynomial, turned around.
const POLY: u32 = 0xEDB8_8320;

const fn table() -> [u32; 256] {
    let mut out = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 == 1 { (c >> 1) ^ POLY } else { c >> 1 };
            bit += 1;
        }
        out[i] = c;
        i += 1;
    }
    out
}

static TABLE: [u32; 256] = table();

/// The checksum of what gave `before` with `b` behind it. `before` is 0 at the start.
pub fn crc32(before: u32, b: &[u8]) -> u32 {
    !b.iter().fold(!before, |c, x| TABLE[((c ^ u32::from(*x)) & 0xFF) as usize] ^ (c >> 8))
}

/// The product of two polynomials, modulo the one of the checksum. The highest bit of each number is its lowest power.
fn times(a: u32, mut b: u32) -> u32 {
    let mut out = 0;
    for bit in (0..32).rev() {
        if (a >> bit) & 1 == 1 {
            out ^= b;
        }
        b = if b & 1 == 1 { (b >> 1) ^ POLY } else { b >> 1 };
    }
    out
}

/// The checksum of two pieces, one behind the other, from the checksum of each and the length of the second one. So one
/// reading of a file tells what its checksum is from different places on.
pub fn behind(first: u32, second: u32, mut long: u64) -> u32 {
    // x to the power of 8, which is one byte, and x to the power of 0.
    let (mut step, mut all) = (1u32 << 23, 1u32 << 31);
    while long > 0 {
        if long & 1 == 1 {
            all = times(step, all);
        }
        step = times(step, step);
        long >>= 1;
    }
    times(all, first) ^ second
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_has_its_known_value() {
        assert_eq!(crc32(0, b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(crc32(0, b"1234"), b"56789"), 0xCBF4_3926, "in two pieces");
        assert_eq!(crc32(0, b""), 0);
    }

    #[test]
    fn two_checksums_give_the_one_of_both_pieces() {
        assert_eq!(behind(crc32(0, b"1234"), crc32(0, b"56789"), 5), 0xCBF4_3926);
        let all: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
        for at in [0, 1, 8, 777, 65_536, 100_000] {
            let (a, b) = all.split_at(at);
            assert_eq!(behind(crc32(0, a), crc32(0, b), b.len() as u64), crc32(0, &all), "{at}");
        }
    }
}
