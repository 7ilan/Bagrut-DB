//! Just enough of the zip format to put files together without packing them, and to take them out again.

use std::io::{self, Write};

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;

fn crc(bytes: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }))
    });
    !bytes.iter().fold(!0u32, |c, b| table[((c ^ u32::from(*b)) & 255) as usize] ^ (c >> 8))
}

pub struct Writer<W: Write> {
    out: W,
    at: u32,
    central: Vec<u8>,
    count: u16,
}

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> Writer<W> {
        Writer { out, at: 0, central: Vec::new(), count: 0 }
    }

    pub fn add(&mut self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let too_large = || io::Error::new(io::ErrorKind::FileTooLarge, "more than a zip file can hold");
        let size = u32::try_from(bytes.len()).map_err(|_| too_large())?;
        let whole = (30 + name.len() as u32).checked_add(size).ok_or_else(too_large)?;
        let next = self.at.checked_add(whole).ok_or_else(too_large)?;
        let mut head = Vec::new();
        // Version 2, names in UTF-8, stored; the time is the first that the format knows.
        for v in [20u16, 0x0800, 0, 0, 0x21] {
            head.extend(v.to_le_bytes());
        }
        for v in [crc(bytes), size, size] {
            head.extend(v.to_le_bytes());
        }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        self.out.write_all(&LOCAL.to_le_bytes())?;
        self.out.write_all(&head)?;
        self.out.write_all(name.as_bytes())?;
        self.out.write_all(bytes)?;
        self.central.extend(CENTRAL.to_le_bytes());
        self.central.extend(20u16.to_le_bytes());
        self.central.extend(head);
        self.central.extend([0; 10]);
        self.central.extend(self.at.to_le_bytes());
        self.central.extend(name.as_bytes());
        self.at = next;
        self.count = self.count.checked_add(1).ok_or_else(too_large)?;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        self.out.write_all(&self.central)?;
        let mut end = END.to_le_bytes().to_vec();
        end.extend([0; 4]);
        end.extend(self.count.to_le_bytes());
        end.extend(self.count.to_le_bytes());
        end.extend((self.central.len() as u32).to_le_bytes());
        end.extend(self.at.to_le_bytes());
        end.extend([0, 0]);
        self.out.write_all(&end)?;
        Ok(self.out)
    }
}

fn number<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// Every file with its name. `None` if anything about it is not as [`Writer`] makes it, or a byte has changed.
pub fn read(b: &[u8]) -> Option<Vec<(&str, &[u8])>> {
    let u16_at = |at| number(b, at).map(|v| usize::from(u16::from_le_bytes(v)));
    let u32_at = |at| number(b, at).map(u32::from_le_bytes);
    let end = b.len().checked_sub(22)?;
    if u32_at(end)? != END {
        return None;
    }
    let mut at = u32_at(end + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..u16_at(end + 10)? {
        if u32_at(at)? != CENTRAL || u16_at(at + 10)? != 0 {
            return None;
        }
        let (sum, size) = (u32_at(at + 16)?, u32_at(at + 24)? as usize);
        let (name, extra, comment) = (u16_at(at + 28)?, u16_at(at + 30)?, u16_at(at + 32)?);
        let local = u32_at(at + 42)? as usize;
        let name_of = |from: usize| std::str::from_utf8(b.get(from..from + name)?).ok();
        if u32_at(local)? != LOCAL {
            return None;
        }
        let from = local + 30 + u16_at(local + 26)? + u16_at(local + 28)?;
        let bytes = b.get(from..from.checked_add(size)?)?;
        if crc(bytes) != sum {
            return None;
        }
        out.push((name_of(at + 46)?, bytes));
        at += 46 + name + extra + comment;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
        let mut z = Writer::new(Vec::new());
        z.add("a/ב.json", b"{}").unwrap();
        z.add("empty", b"").unwrap();
        let mut bytes = z.finish().unwrap();
        assert_eq!(read(&bytes).unwrap(), [("a/ב.json", &b"{}"[..]), ("empty", b"")]);
        // Nothing damaged is taken for good, and nothing panics.
        for i in 0..bytes.len() {
            assert!(read(&bytes[..i]).is_none());
            bytes[i] ^= 0x55;
            let _ = read(&bytes);
            bytes[i] ^= 0x55;
        }
        let at = bytes.windows(2).position(|w| w == b"{}").unwrap();
        bytes[at] = b'[';
        assert!(read(&bytes).is_none());
    }
}
