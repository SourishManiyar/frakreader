//! Unpacks a stream of a PDF that is packed with Deflate (RFC 1950 and 1951), and checks it.
//!
//! Only to find out whether a file is damaged before something is added to it. PDFium reads papers.

/// The numbers of bits of the codes, as they are listed.
const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
/// Of a piece that is repeated: the least length or distance for each code, and how many bits follow.
const LENGTHS: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];
const DISTANCES: [(u16, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    /// Bits of the last byte that have not been used, the lowest one first.
    left: u32,
    count: u8,
}

impl Bits<'_> {
    fn take(&mut self, count: u8) -> Option<u16> {
        while self.count < count {
            self.left |= u32::from(*self.bytes.get(self.at)?) << self.count;
            self.at += 1;
            self.count += 8;
        }
        let taken = self.left & ((1 << count) - 1);
        self.left >>= count;
        self.count -= count;
        u16::try_from(taken).ok()
    }
}

/// Codes of different lengths. The shorter ones come first, and those of a length are in order.
struct Codes {
    /// How many there are of each length.
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0; 16];
        for length in lengths {
            counts[usize::from(*length)] += 1;
        }
        counts[0] = 0;
        // No more than fit.
        let mut free = 1i32;
        for count in &counts[1..] {
            free = 2 * free - i32::from(*count);
            if free < 0 {
                return None;
            }
        }
        let numbers = |wanted: u8| {
            let all = lengths.iter().zip(0..);
            all.filter(move |(own, _)| **own == wanted)
                .map(|(_, symbol)| symbol)
        };
        let symbols = (1..16).flat_map(numbers).collect();
        Some(Self { counts, symbols })
    }

    fn read(&self, bits: &mut Bits<'_>) -> Option<u16> {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for count in &self.counts[1..] {
            code |= bits.take(1)?;
            if code < first + count {
                return self.symbols.get(usize::from(index + code - first)).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// The codes that a block brings with it: for letters and lengths, and for distances.
fn own_codes(bits: &mut Bits<'_>) -> Option<(Codes, Codes)> {
    let letters = usize::from(bits.take(5)?) + 257;
    let distances = usize::from(bits.take(5)?) + 1;
    let count = usize::from(bits.take(4)?) + 4;
    let mut lengths = [0; 19];
    for place in &ORDER[..count] {
        lengths[*place] = bits.take(3)? as u8;
    }
    let packed = Codes::new(&lengths)?;
    let mut lengths: Vec<u8> = Vec::with_capacity(320);
    while lengths.len() < letters + distances {
        let (length, times) = match packed.read(bits)? {
            16 => (*lengths.last()?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            length => (length as u8, 1),
        };
        lengths.extend(std::iter::repeat_n(length, times.into()));
    }
    let fits = lengths.len() == letters + distances;
    let (letters, distances) = lengths.split_at_checked(letters).filter(|_| fits)?;
    Some((Codes::new(letters)?, Codes::new(distances)?))
}

fn fixed_codes() -> Option<(Codes, Codes)> {
    let mut lengths = [8; 288];
    lengths[144..256].fill(9);
    lengths[256..280].fill(7);
    Some((Codes::new(&lengths)?, Codes::new(&[5; 30])?))
}

/// What was packed, if every bit of it makes sense and the sum at its end is right. Nothing if it is
/// longer than `most`.
pub fn unpack(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
    let (head, rest) = bytes.split_first_chunk::<2>()?;
    if head[0] & 15 != 8 || u16::from_be_bytes(*head) % 31 != 0 || head[1] & 32 != 0 {
        return None;
    }
    let mut bits = Bits {
        bytes: rest,
        at: 0,
        left: 0,
        count: 0,
    };
    let mut out = Vec::new();
    loop {
        let is_last = bits.take(1)? == 1;
        let (letters, distances) = match bits.take(2)? {
            0 => {
                (bits.left, bits.count) = (0, 0);
                let (length, check) = (bits.take(16)?, bits.take(16)?);
                let end = bits.at + usize::from(length);
                out.extend_from_slice(rest.get(bits.at..end).filter(|_| length == !check)?);
                bits.at = end;
                if is_last {
                    break;
                }
                continue;
            }
            1 => fixed_codes()?,
            2 => own_codes(&mut bits)?,
            _ => return None,
        };
        loop {
            let symbol = letters.read(&mut bits)?;
            if out.len() > most {
                return None;
            }
            match symbol {
                0..=255 => out.push(symbol as u8),
                256 => break,
                _ => {
                    let (least, more) = LENGTHS.get(usize::from(symbol) - 257)?;
                    let length = least + bits.take(*more)?;
                    let (least, more) = DISTANCES.get(usize::from(distances.read(&mut bits)?))?;
                    let distance = usize::from(*least) + usize::from(bits.take(*more)?);
                    let from = out.len().checked_sub(distance)?;
                    for at in from..from + usize::from(length) {
                        out.push(out[at]);
                    }
                }
            }
        }
        if is_last {
            break;
        }
    }
    let sum = rest.get(bits.at..)?.first_chunk::<4>()?;
    (u32::from_be_bytes(*sum) == adler(&out)).then_some(out)
}

fn adler(bytes: &[u8]) -> u32 {
    const PRIME: u32 = 65521;
    let step = |(a, b): (u32, u32), byte: &u8| {
        let a = (a + u32::from(*byte)) % PRIME;
        (a, (a + b) % PRIME)
    };
    let (a, b) = bytes.iter().fold((1, 0), step);
    b << 16 | a
}

#[cfg(test)]
mod tests {
    use super::unpack;

    /// Made with zlib: with the fixed codes, not packed at all, and with codes of its own.
    const FIXED: &[u8] = &[
        0x78, 0x01, 0xcb, 0xce, 0x2c, 0x49, 0x55, 0xc8, 0x86, 0x11, 0x8a, 0x00, 0x2d, 0x16, 0x05,
        0x69,
    ];
    const STORED: &[u8] = &[
        0x78, 0x01, 0x01, 0x04, 0x00, 0xfb, 0xff, 0x6b, 0x69, 0x74, 0x65, 0x04, 0x38, 0x01, 0xae,
    ];
    const DYNAMIC: &[u8] = &[
        0x78, 0xda, 0xdd, 0xcc, 0x89, 0x11, 0xc0, 0x20, 0x08, 0x00, 0xb0, 0xd9, 0x40, 0x84, 0x13,
        0x2b, 0xe2, 0xcb, 0xfe, 0x9b, 0xf4, 0xba, 0x46, 0x33, 0x40, 0x00, 0x00, 0x13, 0x65, 0x29,
        0xb5, 0xf9, 0xba, 0xc8, 0x6a, 0x33, 0xb2, 0xf6, 0x43, 0xea, 0x21, 0x76, 0xd8, 0xae, 0x38,
        0xd6, 0x2d, 0x83, 0x0c, 0x1b, 0x3c, 0xd0, 0xd0, 0x68, 0xc8, 0xae, 0xe8, 0x72, 0x8d, 0x8f,
        0x49, 0xb8, 0xd2, 0xe9, 0x9a, 0x63, 0x9a, 0x32, 0xde, 0xe5, 0xad, 0x16, 0xc9, 0x94, 0x10,
        0x3e, 0xbf, 0xba, 0x5f, 0x7a, 0x5a, 0x57, 0x86,
    ];

    #[test]
    fn what_zlib_has_packed_is_unpacked() {
        assert_eq!(unpack(FIXED, 100).unwrap(), b"kite kite kite!");
        assert_eq!(unpack(STORED, 100).unwrap(), b"kite");
        let wanted: Vec<u8> = (0..300u32)
            .map(|i| (((i * i) >> 3) % 23) as u8 + 65)
            .collect();
        assert_eq!(unpack(DYNAMIC, 300).unwrap(), wanted);
        assert_eq!(unpack(DYNAMIC, 100), None, "longer than it may be");
    }

    #[test]
    fn every_wrong_or_missing_bit_is_noticed() {
        for packed in [FIXED, STORED, DYNAMIC] {
            let whole = unpack(packed, 1000).unwrap();
            for length in 0..packed.len() {
                assert_eq!(unpack(&packed[..length], 1000), None);
            }
            for bit in 0..packed.len() * 8 {
                let mut wrong = packed.to_vec();
                wrong[bit / 8] ^= 1 << (bit % 8);
                // A few bits, such as those that fill up the last byte, mean nothing.
                assert!(
                    unpack(&wrong, 1000).is_none_or(|own| own == whole),
                    "bit {bit}"
                );
            }
        }
    }
}
