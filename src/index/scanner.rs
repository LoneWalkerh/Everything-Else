use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use crossbeam_channel::Sender;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW,
    FindNextFileW, GetDriveTypeW, GetLogicalDrives, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_DATA, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FIND_FIRST_EX_LARGE_FETCH, OPEN_EXISTING, WIN32_FIND_DATAW,
};
use windows::Win32::System::Ioctl::{FSCTL_ENUM_USN_DATA, MFT_ENUM_DATA_V0, USN_RECORD_V2};
use windows::Win32::System::IO::DeviceIoControl;

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;

pub struct ScannedDir {
    pub path: String,
    pub entries: Vec<ScannedItem>,
}

pub struct ScannedItem {
    pub name: String,
    pub size: u64,
    pub modified: i64,
    pub is_dir: bool,
}

pub fn enumerate_local_drives() -> Vec<String> {
    let mut drives = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if (mask & (1 << i)) != 0 {
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
            let dtype = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
            if dtype == DRIVE_FIXED || dtype == DRIVE_REMOVABLE {
                drives.push(root);
            }
        }
    }
    drives
}

#[inline]
pub fn filetime_to_unix_secs(low: u32, high: u32) -> i64 {
    let ft = ((high as u64) << 32) | (low as u64);
    const EPOCH_DIFF_SECS: i64 = 11_644_473_600;
    (ft / 10_000_000) as i64 - EPOCH_DIFF_SECS
}

/// Attempts ultra-fast NTFS MFT enumeration via `FSCTL_ENUM_USN_DATA`.
/// Returns `true` if successful, `false` if access denied or non-NTFS (caller falls back to FindFirstFileExW).
fn try_scan_ntfs_mft(
    drive_root: &str,
    cancel: &AtomicBool,
    progress: &AtomicUsize,
    tx: &Sender<ScannedDir>,
) -> bool {
    let letter = drive_root.chars().next().unwrap_or('C');
    let vol_path = format!("\\\\.\\{letter}:");
    let wide: Vec<u16> = vol_path.encode_utf16().chain(std::iter::once(0)).collect();

    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_DATA.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };

    let Ok(vol_handle) = handle else {
        return false;
    };
    if vol_handle == INVALID_HANDLE_VALUE {
        return false;
    }

    struct RawMftEntry {
        frn: u64,
        parent_frn: u64,
        name: String,
        is_dir: bool,
    }

    let mut dirs_by_frn: HashMap<u64, (u64, String)> = HashMap::with_capacity(65_536);
    let mut records: Vec<RawMftEntry> = Vec::with_capacity(262_144);

    let mut med = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: 0,
        LowUsn: 0,
        HighUsn: i64::MAX,
    };

    let mut buf = vec![0u8; 256 * 1024];
    let mut bytes_returned = 0u32;
    let mut ok_any = false;

    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let res = unsafe {
            DeviceIoControl(
                vol_handle,
                FSCTL_ENUM_USN_DATA,
                Some(&med as *const _ as *const _),
                std::mem::size_of::<MFT_ENUM_DATA_V0>() as u32,
                Some(buf.as_mut_ptr() as *mut _),
                buf.len() as u32,
                Some(&mut bytes_returned),
                None,
            )
        };
        if res.is_err() || bytes_returned <= 8 {
            break;
        }
        ok_any = true;
        let next_usn = u64::from_le_bytes(buf[0..8].try_into().unwrap());
        med.StartFileReferenceNumber = next_usn;

        let mut offset = 8usize;
        while offset + std::mem::size_of::<USN_RECORD_V2>() <= bytes_returned as usize {
            let rec = unsafe { &*(buf.as_ptr().add(offset) as *const USN_RECORD_V2) };
            if rec.RecordLength == 0 {
                break;
            }
            let name_len = (rec.FileNameLength / 2) as usize;
            let name_off = offset + rec.FileNameOffset as usize;
            if name_off + name_len * 2 <= bytes_returned as usize {
                let slice = unsafe {
                    std::slice::from_raw_parts(buf.as_ptr().add(name_off) as *const u16, name_len)
                };
                let name = OsString::from_wide(slice).to_string_lossy().into_owned();
                let is_dir = (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                if is_dir {
                    dirs_by_frn.insert(rec.FileReferenceNumber, (rec.ParentFileReferenceNumber, name.clone()));
                }
                records.push(RawMftEntry {
                    frn: rec.FileReferenceNumber,
                    parent_frn: rec.ParentFileReferenceNumber,
                    name,
                    is_dir,
                });
            }
            offset += rec.RecordLength as usize;
        }
    }

    unsafe {
        let _ = CloseHandle(vol_handle);
    }

    if !ok_any || records.is_empty() {
        return false;
    }

    let root_prefix = format!("{letter}:");
    let mut path_cache: HashMap<u64, String> = HashMap::with_capacity(dirs_by_frn.len());

    fn resolve_dir(
        frn: u64,
        root: &str,
        dirs: &HashMap<u64, (u64, String)>,
        cache: &mut HashMap<u64, String>,
        depth: u32,
    ) -> String {
        if depth > 64 {
            return root.to_string();
        }
        if let Some(cached) = cache.get(&frn) {
            return cached.clone();
        }
        let Some((parent, name)) = dirs.get(&frn) else {
            return root.to_string();
        };
        if *parent == frn {
            return root.to_string();
        }
        let parent_path = resolve_dir(*parent, root, dirs, cache, depth + 1);
        let full = format!("{parent_path}\\{name}");
        cache.insert(frn, full.clone());
        full
    }

    let mut grouped: HashMap<String, Vec<ScannedItem>> = HashMap::with_capacity(dirs_by_frn.len());
    for rec in records {
        let _ = rec.frn;
        let dir_path = resolve_dir(rec.parent_frn, &root_prefix, &dirs_by_frn, &mut path_cache, 0);
        grouped.entry(dir_path).or_default().push(ScannedItem {
            name: rec.name,
            size: 0,
            modified: 0,
            is_dir: rec.is_dir,
        });
    }

    for (path, entries) in grouped {
        progress.fetch_add(entries.len(), Ordering::Relaxed);
        let _ = tx.send(ScannedDir { path, entries });
    }

    true
}

fn scan_single_dir(dir_path: &str) -> (Vec<ScannedItem>, Vec<String>) {
    let mut items = Vec::with_capacity(32);
    let mut subdirs = Vec::new();

    let mut pattern = String::with_capacity(dir_path.len() + 8);
    if !dir_path.starts_with(r"\\?\") {
        pattern.push_str(r"\\?\");
    }
    pattern.push_str(dir_path);
    if !pattern.ends_with('\\') {
        pattern.push('\\');
    }
    pattern.push('*');

    let wide: Vec<u16> = pattern.encode_utf16().chain(std::iter::once(0)).collect();
    let mut find_data = WIN32_FIND_DATAW::default();

    let handle: HANDLE = unsafe {
        match FindFirstFileExW(
            PCWSTR(wide.as_ptr()),
            FindExInfoBasic,
            &mut find_data as *mut WIN32_FIND_DATAW as *mut _,
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        ) {
            Ok(h) => h,
            Err(_) => return (items, subdirs),
        }
    };

    if handle == INVALID_HANDLE_VALUE {
        return (items, subdirs);
    }

    let base_dir = dir_path.trim_end_matches('\\');

    loop {
        let name_len = find_data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(find_data.cFileName.len());
        let name_slice = &find_data.cFileName[..name_len];

        let is_dot = name_len == 1 && name_slice[0] == b'.' as u16;
        let is_dotdot = name_len == 2 && name_slice[0] == b'.' as u16 && name_slice[1] == b'.' as u16;

        if !is_dot && !is_dotdot && name_len > 0 {
            let name = OsString::from_wide(name_slice).to_string_lossy().into_owned();
            let attrs = find_data.dwFileAttributes;
            let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
            let is_reparse = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
            let size = if is_dir {
                0
            } else {
                ((find_data.nFileSizeHigh as u64) << 32) | (find_data.nFileSizeLow as u64)
            };
            let modified = filetime_to_unix_secs(
                find_data.ftLastWriteTime.dwLowDateTime,
                find_data.ftLastWriteTime.dwHighDateTime,
            );

            if is_dir && !is_reparse {
                let mut child = String::with_capacity(base_dir.len() + 1 + name.len());
                child.push_str(base_dir);
                child.push('\\');
                child.push_str(&name);
                subdirs.push(child);
            }

            items.push(ScannedItem {
                name,
                size,
                modified,
                is_dir,
            });
        }

        if unsafe { FindNextFileW(handle, &mut find_data) }.is_err() {
            break;
        }
    }

    unsafe {
        let _ = FindClose(handle);
    }

    (items, subdirs)
}

pub fn scan_all_drives(
    drives: &[String],
    cancel: Arc<AtomicBool>,
    progress_count: Arc<AtomicUsize>,
    tx: Sender<ScannedDir>,
) {
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(num_cpus_bounded())
        .build()
        .ok();

    let run = || {
        rayon::scope(|s| {
            let cancel_ref = &*cancel;
            let progress_ref = &*progress_count;
            let tx_ref = &tx;
            for drive in drives {
                let drive_root = drive.clone();
                s.spawn(move |s2| {
                    if !try_scan_ntfs_mft(&drive_root, cancel_ref, progress_ref, tx_ref) {
                        let drive_path = drive_root.trim_end_matches('\\').to_string();
                        scan_recursive(s2, drive_path, cancel_ref, progress_ref, tx_ref);
                    }
                });
            }
        });
    };

    if let Some(p) = pool {
        p.install(run);
    } else {
        run();
    }
}

fn scan_recursive<'scope>(
    scope: &rayon::Scope<'scope>,
    dir_path: String,
    cancel: &'scope AtomicBool,
    progress: &'scope AtomicUsize,
    tx: &'scope Sender<ScannedDir>,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }

    let (items, subdirs) = scan_single_dir(&dir_path);
    if !items.is_empty() {
        progress.fetch_add(items.len(), Ordering::Relaxed);
        let _ = tx.send(ScannedDir {
            path: dir_path,
            entries: items,
        });
    }

    if subdirs.len() > 1 {
        for sub in subdirs {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            scope.spawn(move |s2| {
                scan_recursive(s2, sub, cancel, progress, tx);
            });
        }
    } else if let Some(sub) = subdirs.into_iter().next() {
        scan_recursive(scope, sub, cancel, progress, tx);
    }
}

fn num_cpus_bounded() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 16))
        .unwrap_or(4)
}
