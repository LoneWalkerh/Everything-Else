pub mod scanner;

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::config::index_cache_path;

const MAGIC: &[u8; 8] = b"EEIDX004";
const DIR_MASK: u32 = 0x3FFF_FFFF;
const FLAG_DIR_BIT: u32 = 1 << 30;
const FLAG_DELETED_BIT: u32 = 1 << 31;

/// Compact 18-byte entry.
#[repr(C, packed(2))]
#[derive(Clone, Copy)]
pub struct FileEntry {
    pub name_offset: u32,
    pub dir_and_flags: u32,
    pub size_kb_or_bytes: u32,
    pub modified: u32,
    pub name_len: u16,
}

#[repr(C, packed(2))]
#[derive(Clone, Copy)]
pub struct DirSpan {
    pub offset: u32,
    pub len: u16,
}

impl FileEntry {
    #[inline]
    pub fn dir_id(&self) -> u32 {
        self.dir_and_flags & DIR_MASK
    }

    #[inline]
    pub fn is_dir(&self) -> bool {
        (self.dir_and_flags & FLAG_DIR_BIT) != 0
    }

    #[inline]
    pub fn is_deleted(&self) -> bool {
        (self.dir_and_flags & FLAG_DELETED_BIT) != 0
    }
}

pub struct FileIndex {
    pub dir_arena: Vec<u8>,
    pub dir_spans: Vec<DirSpan>,
    pub dir_map: HashMap<u64, u32>,
    pub name_arena: Vec<u8>,
    pub entries: Vec<FileEntry>,
    pub large_sizes: HashMap<u32, u64>,
    pub active_count: usize,
    pub pre_sorted_by_name: bool,
}

impl Default for FileIndex {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl FileIndex {
    pub fn new() -> Self {
        Self {
            dir_arena: Vec::with_capacity(1024 * 1024),
            dir_spans: Vec::with_capacity(16_384),
            dir_map: HashMap::with_capacity(16_384),
            name_arena: Vec::with_capacity(4 * 1024 * 1024),
            entries: Vec::with_capacity(131_072),
            large_sizes: HashMap::new(),
            active_count: 0,
            pre_sorted_by_name: false,
        }
    }

    pub fn clear(&mut self) {
        self.dir_arena.clear();
        self.dir_spans.clear();
        self.dir_map.clear();
        self.name_arena.clear();
        self.entries.clear();
        self.large_sizes.clear();
        self.active_count = 0;
        self.pre_sorted_by_name = false;
    }

    pub fn shrink_after_load(&mut self) {
        self.dir_arena.shrink_to_fit();
        self.dir_spans.shrink_to_fit();
        self.name_arena.shrink_to_fit();
        self.entries.shrink_to_fit();
        self.dir_map = HashMap::new();
    }

    fn ensure_dir_map(&mut self) {
        if self.dir_map.is_empty() && !self.dir_spans.is_empty() {
            self.dir_map.reserve(self.dir_spans.len());
            for (i, sp) in self.dir_spans.iter().enumerate() {
                let s = &self.dir_arena[sp.offset as usize..sp.offset as usize + sp.len as usize];
                self.dir_map.insert(fnv1a_64(s), i as u32);
            }
        }
    }

    #[inline]
    pub fn entry_size(&self, idx: usize) -> u64 {
        let s = self.entries[idx].size_kb_or_bytes;
        if s == u32::MAX {
            self.large_sizes.get(&(idx as u32)).copied().unwrap_or(u32::MAX as u64)
        } else {
            s as u64
        }
    }

    #[inline]
    pub fn entry_modified(&self, idx: usize) -> i64 {
        self.entries[idx].modified as i64
    }

    #[inline]
    pub fn entry_name(&self, idx: usize) -> &str {
        let e = &self.entries[idx];
        let start = e.name_offset as usize;
        let end = start + e.name_len as usize;
        unsafe { std::str::from_utf8_unchecked(&self.name_arena[start..end]) }
    }

    #[inline]
    pub fn dir_str(&self, dir_id: u32) -> &str {
        let sp = &self.dir_spans[dir_id as usize];
        let start = sp.offset as usize;
        let end = start + sp.len as usize;
        unsafe { std::str::from_utf8_unchecked(&self.dir_arena[start..end]) }
    }

    #[inline]
    pub fn entry_dir(&self, idx: usize) -> &str {
        self.dir_str(self.entries[idx].dir_id())
    }

    #[inline]
    pub fn entry_ext_lower(&self, idx: usize) -> String {
        let e = &self.entries[idx];
        if e.is_dir() {
            return String::new();
        }
        let name = self.entry_name(idx);
        match name.rfind('.') {
            Some(pos) if pos > 0 && pos + 1 < name.len() => name[pos + 1..].to_ascii_lowercase(),
            _ => String::new(),
        }
    }

    #[inline]
    pub fn entry_ext_eq_ignore_case(&self, idx: usize, ext_lower: &str) -> bool {
        let e = &self.entries[idx];
        if e.is_dir() {
            return false;
        }
        let name = self.entry_name(idx);
        match name.rfind('.') {
            Some(pos) if pos > 0 && pos + 1 < name.len() => {
                name[pos + 1..].eq_ignore_ascii_case(ext_lower)
            }
            _ => false,
        }
    }

    pub fn entry_full_path(&self, idx: usize) -> String {
        let dir = self.entry_dir(idx);
        let name = self.entry_name(idx);
        let mut s = String::with_capacity(dir.len() + 1 + name.len());
        s.push_str(dir);
        if !dir.ends_with('\\') {
            s.push('\\');
        }
        s.push_str(name);
        s
    }

    pub fn get_or_insert_dir(&mut self, dir_path: &str) -> u32 {
        self.ensure_dir_map();
        let normalized = normalize_dir(dir_path);
        let h = fnv1a_64(normalized.as_bytes());
        if let Some(&id) = self.dir_map.get(&h) {
            if self.dir_str(id) == normalized {
                return id;
            }
        }
        let id = self.dir_spans.len() as u32;
        let offset = self.dir_arena.len() as u32;
        let len = normalized.len().min(u16::MAX as usize) as u16;
        self.dir_arena.extend_from_slice(&normalized.as_bytes()[..len as usize]);
        self.dir_spans.push(DirSpan { offset, len });
        self.dir_map.entry(h).or_insert(id);
        id
    }

    pub fn add_entry(&mut self, dir_id: u32, name: &str, size: u64, modified: i64, is_dir: bool) {
        if name.len() > u16::MAX as usize {
            return;
        }
        let name_offset = self.name_arena.len() as u32;
        self.name_arena.extend_from_slice(name.as_bytes());
        let dir_and_flags = (dir_id & DIR_MASK) | if is_dir { FLAG_DIR_BIT } else { 0 };
        let entry_idx = self.entries.len() as u32;
        let size_u32 = if size >= u32::MAX as u64 {
            self.large_sizes.insert(entry_idx, size);
            u32::MAX
        } else {
            size as u32
        };

        self.entries.push(FileEntry {
            name_offset,
            dir_and_flags,
            size_kb_or_bytes: size_u32,
            modified: modified.clamp(0, u32::MAX as i64) as u32,
            name_len: name.len() as u16,
        });
        self.active_count += 1;
        self.pre_sorted_by_name = false;
    }

    pub fn sort_by_name_in_place(&mut self) {
        use rayon::prelude::*;
        let arena = &self.name_arena;
        if self.large_sizes.is_empty() {
            self.entries.par_sort_unstable_by(|a, b| {
                let sa = &arena[a.name_offset as usize..a.name_offset as usize + a.name_len as usize];
                let sb = &arena[b.name_offset as usize..b.name_offset as usize + b.name_len as usize];
                cmp_ascii_ci(sa, sb)
            });
        } else {
            let mut pairs: Vec<(u32, FileEntry)> = self
                .entries
                .iter()
                .enumerate()
                .map(|(i, &e)| (i as u32, e))
                .collect();
            pairs.par_sort_unstable_by(|(_, a), (_, b)| {
                let sa = &arena[a.name_offset as usize..a.name_offset as usize + a.name_len as usize];
                let sb = &arena[b.name_offset as usize..b.name_offset as usize + b.name_len as usize];
                cmp_ascii_ci(sa, sb)
            });
            let mut new_large = HashMap::new();
            self.entries.clear();
            for (new_idx, (old_idx, e)) in pairs.into_iter().enumerate() {
                if e.size_kb_or_bytes == u32::MAX {
                    if let Some(&sz) = self.large_sizes.get(&old_idx) {
                        new_large.insert(new_idx as u32, sz);
                    }
                }
                self.entries.push(e);
            }
            self.large_sizes = new_large;
        }
        self.pre_sorted_by_name = true;
    }

    pub fn upsert_path(&mut self, full_path: &Path) {
        let Some(parent) = full_path.parent() else {
            return;
        };
        let Some(name_os) = full_path.file_name() else {
            return;
        };
        let name = name_os.to_string_lossy();
        let parent_str = parent.to_string_lossy();
        let dir_id = self.get_or_insert_dir(&parent_str);

        let meta = match std::fs::metadata(full_path) {
            Ok(m) => m,
            Err(_) => return,
        };
        let is_dir = meta.is_dir();
        let size = if is_dir { 0 } else { meta.len() };
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            if !e.is_deleted()
                && e.dir_id() == dir_id
                && self.entry_name(i).eq_ignore_ascii_case(&name)
            {
                let size_u32 = if size >= u32::MAX as u64 {
                    self.large_sizes.insert(i as u32, size);
                    u32::MAX
                } else {
                    size as u32
                };
                self.entries[i].size_kb_or_bytes = size_u32;
                self.entries[i].modified = modified.clamp(0, u32::MAX as i64) as u32;
                self.entries[i].dir_and_flags =
                    (dir_id & DIR_MASK) | if is_dir { FLAG_DIR_BIT } else { 0 };
                return;
            }
        }

        self.add_entry(dir_id, &name, size, modified, is_dir);
    }

    pub fn remove_path(&mut self, full_path: &Path) {
        self.ensure_dir_map();
        let Some(parent) = full_path.parent() else {
            return;
        };
        let Some(name_os) = full_path.file_name() else {
            return;
        };
        let parent_str = normalize_dir(&parent.to_string_lossy()).to_string();
        let name = name_os.to_string_lossy();
        let h = fnv1a_64(parent_str.as_bytes());

        let mut was_dir = false;
        if let Some(&dir_id) = self.dir_map.get(&h) {
            if self.dir_str(dir_id) == parent_str {
                for i in 0..self.entries.len() {
                    if !self.entries[i].is_deleted()
                        && self.entries[i].dir_id() == dir_id
                        && self.entry_name(i).eq_ignore_ascii_case(&name)
                    {
                        was_dir = self.entries[i].is_dir();
                        self.entries[i].dir_and_flags |= FLAG_DELETED_BIT;
                        self.active_count = self.active_count.saturating_sub(1);
                    }
                }
            }
        }

        if was_dir {
            let full_prefix = normalize_dir(&full_path.to_string_lossy()).to_ascii_lowercase();
            let prefix_slash = format!("{full_prefix}\\");
            for i in 0..self.entries.len() {
                if !self.entries[i].is_deleted() {
                    let d = self.entry_dir(i).to_ascii_lowercase();
                    if d == full_prefix || d.starts_with(&prefix_slash) {
                        self.entries[i].dir_and_flags |= FLAG_DELETED_BIT;
                        self.active_count = self.active_count.saturating_sub(1);
                    }
                }
            }
        }
    }

    pub fn save_to_cache(&self) -> std::io::Result<()> {
        let path = index_cache_path();
        let tmp_path = path.with_extension("bin.tmp");
        let file = File::create(&tmp_path)?;
        let mut w = BufWriter::with_capacity(256 * 1024, file);

        w.write_all(MAGIC)?;
        w.write_all(&(self.dir_arena.len() as u64).to_le_bytes())?;
        w.write_all(&self.dir_arena)?;

        w.write_all(&(self.dir_spans.len() as u32).to_le_bytes())?;
        for sp in &self.dir_spans {
            let off = sp.offset;
            let len = sp.len;
            w.write_all(&off.to_le_bytes())?;
            w.write_all(&len.to_le_bytes())?;
        }

        w.write_all(&(self.name_arena.len() as u64).to_le_bytes())?;
        w.write_all(&self.name_arena)?;

        let active_count = self.entries.iter().filter(|e| !e.is_deleted()).count() as u64;
        w.write_all(&active_count.to_le_bytes())?;
        for e in &self.entries {
            if e.is_deleted() {
                continue;
            }
            let name_offset = e.name_offset;
            let dir_and_flags = e.dir_and_flags;
            let size_u32 = e.size_kb_or_bytes;
            let modified = e.modified;
            let name_len = e.name_len;
            w.write_all(&name_offset.to_le_bytes())?;
            w.write_all(&dir_and_flags.to_le_bytes())?;
            w.write_all(&size_u32.to_le_bytes())?;
            w.write_all(&modified.to_le_bytes())?;
            w.write_all(&name_len.to_le_bytes())?;
        }
        w.write_all(&(self.large_sizes.len() as u32).to_le_bytes())?;
        for (&idx, &sz) in &self.large_sizes {
            w.write_all(&idx.to_le_bytes())?;
            w.write_all(&sz.to_le_bytes())?;
        }
        w.flush()?;
        drop(w);
        let _ = std::fs::rename(&tmp_path, &path);
        Ok(())
    }

    pub fn load_from_cache(&mut self) -> std::io::Result<()> {
        let path = index_cache_path();
        let file = File::open(path)?;
        let mut r = BufReader::with_capacity(256 * 1024, file);

        let mut magic = [0u8; 8];
        r.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Invalid index magic",
            ));
        }

        self.clear();

        let dir_arena_len = read_u64(&mut r)? as usize;
        self.dir_arena = vec![0u8; dir_arena_len];
        r.read_exact(&mut self.dir_arena)?;

        let dir_count = read_u32(&mut r)? as usize;
        self.dir_spans = Vec::with_capacity(dir_count);
        let mut drec = [0u8; 6];
        for _ in 0..dir_count {
            r.read_exact(&mut drec)?;
            let offset = u32::from_le_bytes(drec[0..4].try_into().unwrap());
            let len = u16::from_le_bytes(drec[4..6].try_into().unwrap());
            self.dir_spans.push(DirSpan { offset, len });
        }

        let name_len = read_u64(&mut r)? as usize;
        self.name_arena = vec![0u8; name_len];
        r.read_exact(&mut self.name_arena)?;

        let entry_count = read_u64(&mut r)? as usize;
        self.entries = Vec::with_capacity(entry_count);
        let mut rec = [0u8; 18];
        for _ in 0..entry_count {
            r.read_exact(&mut rec)?;
            let name_offset = u32::from_le_bytes(rec[0..4].try_into().unwrap());
            let dir_and_flags = u32::from_le_bytes(rec[4..8].try_into().unwrap());
            let size_kb_or_bytes = u32::from_le_bytes(rec[8..12].try_into().unwrap());
            let modified = u32::from_le_bytes(rec[12..16].try_into().unwrap());
            let name_len = u16::from_le_bytes(rec[16..18].try_into().unwrap());
            self.entries.push(FileEntry {
                name_offset,
                dir_and_flags,
                size_kb_or_bytes,
                modified,
                name_len,
            });
        }

        let large_count = read_u32(&mut r)? as usize;
        self.large_sizes.reserve(large_count);
        for _ in 0..large_count {
            let idx = read_u32(&mut r)?;
            let sz = read_u64(&mut r)?;
            self.large_sizes.insert(idx, sz);
        }

        self.active_count = self.entries.len();
        self.pre_sorted_by_name = true;
        Ok(())
    }
}

#[inline]
pub fn cmp_ascii_ci(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let min_len = a.len().min(b.len());
    for i in 0..min_len {
        let ca = a[i].to_ascii_lowercase();
        let cb = b[i].to_ascii_lowercase();
        if ca != cb {
            return ca.cmp(&cb);
        }
    }
    a.len().cmp(&b.len())
}

#[inline]
fn normalize_dir(s: &str) -> &str {
    if s.len() > 3 && s.ends_with('\\') {
        s.trim_end_matches('\\')
    } else {
        s
    }
}

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64(r: &mut impl Read) -> std::io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}
