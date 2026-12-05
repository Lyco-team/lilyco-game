//! RGSS3a 归档读取器（内联自 yuzu-rgss3a，零外部依赖）。
//! 与 lilyco-game 同仓，避免跨仓 path 依赖污染 `cargo fmt --all`。
//! 格式：RGSSAD\0 + 版本；v3 TOC 16 字节/条（magic XOR）；数据逐 u32 XOR 流。
//! 安全：有界读取、条目/名字长上限、拒绝绝对路径与 `..`、不执行归档内代码。

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path};

const HEADER: &[u8; 7] = b"RGSSAD\0";
const MAX_ENTRIES: usize = 1_000_000;
const MAX_NAME_LEN: u32 = 4096;

#[derive(Debug)]
pub enum Error {
    NotRgss,
    UnsupportedVersion(u8),
    Io(std::io::Error),
    BadIndex(String),
    OutOfBounds(String),
    UnsafeName(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotRgss => write!(f, "不是 RGSS 归档（魔数不符）"),
            Error::UnsupportedVersion(v) => write!(f, "不支持的 RGSS 版本: {v}"),
            Error::Io(e) => write!(f, "IO: {e}"),
            Error::BadIndex(s) => write!(f, "RGSS 索引非法: {s}"),
            Error::OutOfBounds(s) => write!(f, "RGSS 数据越界: {s}"),
            Error::UnsafeName(s) => write!(f, "RGSS 文件名不安全: {s}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn advance_magic(magic: &mut u32) -> u32 {
    let old = *magic;
    *magic = magic.wrapping_mul(7).wrapping_add(3);
    old
}

fn read_u32(stream: &mut File) -> Result<u32> {
    let mut buf = [0u8; 4];
    stream.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub offset: u32,
    pub size: u32,
    pub start_magic: u32,
}

pub struct Archive {
    version: u8,
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
    stream: File,
    file_len: u64,
}

impl Archive {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut stream = File::open(path)?;
        let file_len = stream.metadata()?.len();
        let mut header = [0u8; 8];
        stream.read_exact(&mut header)?;
        if &header[..7] != HEADER {
            return Err(Error::NotRgss);
        }
        let version = header[7];
        if !(1..=3).contains(&version) {
            return Err(Error::UnsupportedVersion(version));
        }
        let entries = if version == 3 {
            read_index_v3(&mut stream, file_len)?
        } else {
            read_index_v1_v2(&mut stream, file_len)?
        };
        let mut index = HashMap::with_capacity(entries.len());
        for (i, e) in entries.iter().enumerate() {
            index.entry(e.name.clone()).or_insert(i);
        }
        stream.seek(SeekFrom::Start(0))?;
        Ok(Archive {
            version,
            entries,
            index,
            stream,
            file_len,
        })
    }

    pub fn version(&self) -> u8 {
        self.version
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let mut result = Vec::new();
        self.copy_to(name, &mut result)?;
        Ok(result)
    }

    pub fn copy_to(&mut self, name: &str, output: &mut impl Write) -> Result<()> {
        let i = *self
            .index
            .get(name)
            .ok_or_else(|| Error::BadIndex(format!("条目不存在: {name}")))?;
        let entry = self.entries[i].clone();
        let end = entry.offset as u64 + entry.size as u64;
        if end > self.file_len {
            return Err(Error::OutOfBounds(format!(
                "{} offset={} size={} 超出文件长度 {}",
                entry.name, entry.offset, entry.size, self.file_len
            )));
        }
        self.stream.seek(SeekFrom::Start(entry.offset as u64))?;
        let mut buf = [0; 32 * 1024];
        let mut remaining = entry.size as usize;
        let mut magic = entry.start_magic;
        while remaining > 0 {
            let length = remaining.min(buf.len());
            self.stream.read_exact(&mut buf[..length])?;
            decrypt_in_place(&mut buf[..length], &mut magic);
            output.write_all(&buf[..length])?;
            remaining -= length;
        }
        Ok(())
    }
}

fn safe_name(raw: &[u8]) -> Result<String> {
    let s =
        String::from_utf8(raw.to_vec()).map_err(|_| Error::BadIndex("文件名不是 UTF-8".into()))?;
    let normalized = s.replace('\\', "/");
    let path = Path::new(&normalized);
    if normalized.is_empty()
        || normalized.split('/').any(|segment| {
            segment.is_empty()
                || segment.ends_with(['.', ' '])
                || segment.contains([':', '<', '>', '|', '"', '*', '?'])
                || segment.chars().any(char::is_control)
                || windows_device_name(segment)
        })
        || path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::UnsafeName(normalized));
    }
    Ok(normalized)
}

fn windows_device_name(segment: &str) -> bool {
    let name = segment
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || matches!(
        name.strip_prefix("COM")
            .or_else(|| name.strip_prefix("LPT")),
        Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

fn read_index_v3(stream: &mut File, file_len: u64) -> Result<Vec<Entry>> {
    let mut magic = read_u32(stream)?;
    magic = magic.wrapping_mul(9).wrapping_add(3);
    let mut entries = Vec::new();
    while entries.len() < MAX_ENTRIES {
        let mut offset = read_u32(stream)?;
        offset ^= magic;
        if offset == 0 {
            break;
        }
        let mut size = read_u32(stream)?;
        size ^= magic;
        let mut start_magic = read_u32(stream)?;
        start_magic ^= magic;
        let mut name_len = read_u32(stream)?;
        name_len ^= magic;
        if name_len == 0 || name_len > MAX_NAME_LEN {
            return Err(Error::BadIndex(format!("非法文件名长度: {name_len}")));
        }
        let mut name = vec![0u8; name_len as usize];
        stream.read_exact(&mut name)?;
        for (i, b) in name.iter_mut().enumerate() {
            *b ^= (magic >> (8 * (i % 4))) as u8;
        }
        let name = safe_name(&name)?;
        if offset as u64 + size as u64 > file_len {
            return Err(Error::OutOfBounds(format!("{name} 数据越界")));
        }
        entries.push(Entry {
            name,
            offset,
            size,
            start_magic,
        });
    }
    Ok(entries)
}

fn read_index_v1_v2(stream: &mut File, file_len: u64) -> Result<Vec<Entry>> {
    let mut magic = 0xDEAD_CAFE_u32;
    let mut entries = Vec::new();
    loop {
        let name_len = match read_u32(stream) {
            Ok(v) => v,
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e),
        };
        let name_len = name_len ^ advance_magic(&mut magic);
        if name_len == 0 || name_len > MAX_NAME_LEN {
            return Err(Error::BadIndex(format!("非法文件名长度: {name_len}")));
        }
        let mut name = vec![0u8; name_len as usize];
        stream.read_exact(&mut name)?;
        for b in name.iter_mut() {
            *b ^= advance_magic(&mut magic) as u8;
        }
        let name = safe_name(&name)?;
        let mut size = read_u32(stream)?;
        size ^= advance_magic(&mut magic);
        let offset = stream.stream_position()? as u32;
        let start_magic = magic;
        if offset as u64 + size as u64 > file_len {
            return Err(Error::OutOfBounds(format!("{name} 数据越界")));
        }
        stream.seek(SeekFrom::Current(size as i64))?;
        entries.push(Entry {
            name,
            offset,
            size,
            start_magic,
        });
        if entries.len() >= MAX_ENTRIES {
            break;
        }
    }
    Ok(entries)
}

fn decrypt_in_place(buf: &mut [u8], magic: &mut u32) {
    let chunks = buf.len() / 4;
    for chunk in buf[..chunks * 4].chunks_exact_mut(4) {
        let key = advance_magic(magic);
        let v = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) ^ key;
        chunk.copy_from_slice(&v.to_le_bytes());
    }
    for (i, b) in buf[chunks * 4..].iter_mut().enumerate() {
        *b ^= (*magic >> (i * 8)) as u8;
    }
}

/// 只在测试里造归档。lib target 的测试不用它，所以允许它在那边空着。
#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn write_test_archive(path: &Path, name: &str, data: &[u8]) {
    let init = 0x6343_u32;
    let index_key = init.wrapping_mul(9).wrapping_add(3);
    let data_key = 0xDEAD_CAFE_u32;
    let mut bytes = b"RGSSAD\0\x03".to_vec();
    bytes.extend_from_slice(&init.to_le_bytes());
    let offset = (12 + 16 + name.len() + 4) as u32;
    for number in [offset, data.len() as u32, data_key, name.len() as u32] {
        bytes.extend_from_slice(&(number ^ index_key).to_le_bytes());
    }
    for (index, byte) in name.bytes().enumerate() {
        bytes.push(byte ^ index_key.to_le_bytes()[index % 4]);
    }
    bytes.extend_from_slice(&index_key.to_le_bytes());
    let mut key = data_key;
    for chunk in data.chunks(4) {
        let word = advance_magic(&mut key).to_le_bytes();
        bytes.extend(chunk.iter().zip(word).map(|(byte, mask)| byte ^ mask));
    }
    std::fs::write(path, bytes).unwrap();
}
