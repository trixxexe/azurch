//! Native Windows NTFS Master File Table (MFT) + USN Journal indexer & real-time watcher.
//!
//! Uses Win32 `DeviceIoControl` (`FSCTL_QUERY_USN_JOURNAL`, `FSCTL_ENUM_USN_DATA`,
//! `FSCTL_READ_USN_JOURNAL`) to index millions of files in ~1-2 seconds and track
//! live filesystem mutations with near-zero idle CPU/RAM.

#[cfg(windows)]
mod imp {
    use crate::index::{EntryFlags, FileId, FileIndex};
    use crate::scanner::IndexEvent;
    use anyhow::{bail, Context, Result};
    use crossbeam_channel::Sender;
    use parking_lot::RwLock;
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Instant;
    use tracing::{debug, info, warn};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows::Win32::System::Ioctl::{
        FSCTL_ENUM_USN_DATA, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, MFT_ENUM_DATA_V0,
        READ_USN_JOURNAL_DATA_V0, USN_JOURNAL_DATA_V0, USN_REASON_CLOSE,
        USN_REASON_DATA_EXTEND, USN_REASON_DATA_OVERWRITE, USN_REASON_FILE_CREATE,
        USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME, USN_REASON_RENAME_OLD_NAME,
        USN_RECORD_V2,
    };
    use windows::Win32::System::IO::DeviceIoControl;

    const DRIVE_FIXED: u32 = 3;
    const GENERIC_READ_ACCESS: u32 = 0x8000_0000;

    #[derive(Debug, Clone)]
    pub struct NtfsVolume {
        pub drive_letter: char,
        pub root_path: String,
        pub volume_device_path: String,
        pub label: String,
    }

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsString::from(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Discovers all fixed NTFS volumes on the system (e.g. `C:\`, `D:\`).
    pub fn discover_ntfs_volumes() -> Vec<NtfsVolume> {
        let mut buf = vec![0u16; 512];
        let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
        if len == 0 {
            return Vec::new();
        }

        let mut volumes = Vec::new();
        let mut i = 0;
        while i < len {
            let start = i;
            while i < len && buf[i] != 0 {
                i += 1;
            }
            if i == start {
                break;
            }
            let drive_slice = &buf[start..i];
            i += 1;

            let drive_type = unsafe { GetDriveTypeW(PCWSTR(drive_slice.as_ptr())) };
            if drive_type != DRIVE_FIXED {
                continue;
            }

            let mut label_buf = [0u16; 260];
            let mut fs_buf = [0u16; 64];
            let ok = unsafe {
                GetVolumeInformationW(
                    PCWSTR(drive_slice.as_ptr()),
                    Some(&mut label_buf),
                    None,
                    None,
                    None,
                    Some(&mut fs_buf),
                )
            }
            .is_ok();

            if !ok {
                continue;
            }

            let fs_name = OsString::from_wide(
                &fs_buf[..fs_buf.iter().position(|&c| c == 0).unwrap_or(fs_buf.len())],
            )
            .to_string_lossy()
            .into_owned();

            if !fs_name.eq_ignore_ascii_case("NTFS") {
                continue;
            }

            let root_path = OsString::from_wide(drive_slice)
                .to_string_lossy()
                .into_owned();
            let drive_letter = root_path.chars().next().unwrap_or('C');
            let label_end = label_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(label_buf.len());
            let label = OsString::from_wide(&label_buf[..label_end])
                .to_string_lossy()
                .into_owned();
            let display_label = if label.is_empty() {
                format!("Local Disk ({drive_letter}:)")
            } else {
                format!("{label} ({drive_letter}:)")
            };

            volumes.push(NtfsVolume {
                drive_letter,
                root_path,
                volume_device_path: format!(r"\\.\{drive_letter}:"),
                label: display_label,
            });
        }

        volumes
    }

    fn open_volume_handle(device_path: &str) -> Result<OwnedHandle> {
        let wide = to_wide(device_path);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ_ACCESS,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }
        .with_context(|| format!("Failed to open volume {device_path} (run as Administrator for raw MFT/USN access)"))?;

        if handle == INVALID_HANDLE_VALUE {
            bail!("Invalid handle for volume {device_path}");
        }
        Ok(OwnedHandle(handle))
    }

    /// Indexes an entire NTFS volume by streaming its MFT via `FSCTL_ENUM_USN_DATA`.
    pub fn index_ntfs_volume(
        index: &Arc<RwLock<FileIndex>>,
        vol: &NtfsVolume,
        events: Option<&Sender<IndexEvent>>,
    ) -> Result<(u16, u64, i64, usize)> {
        let start = Instant::now();
        if let Some(tx) = events {
            let _ = tx.send(IndexEvent::ScanStarted {
                root: vol.root_path.clone(),
            });
        }

        let handle = open_volume_handle(&vol.volume_device_path)?;

        let mut journal = USN_JOURNAL_DATA_V0::default();
        let mut bytes_returned = 0u32;
        unsafe {
            DeviceIoControl(
                handle.0,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some((&mut journal as *mut USN_JOURNAL_DATA_V0).cast()),
                std::mem::size_of::<USN_JOURNAL_DATA_V0>() as u32,
                Some(&mut bytes_returned),
                None,
            )
        }
        .context("FSCTL_QUERY_USN_JOURNAL failed")?;

        let volume_idx = {
            let mut idx = index.write();
            let v_id = idx.add_volume(vol.root_path.clone(), vol.label.clone(), true);
            if let Some(v) = idx.volumes.get_mut(v_id as usize) {
                v.usn_journal_id = journal.UsnJournalID;
                v.next_usn = journal.NextUsn;
            }
            v_id
        };

        // Buffer for MFT enumeration (1 MB for high-throughput streaming)
        const BUF_SIZE: usize = 1024 * 1024;
        let mut buffer = vec![0u8; BUF_SIZE];
        let mut enum_data = MFT_ENUM_DATA_V0 {
            StartFileReferenceNumber: 0,
            LowUsn: 0,
            HighUsn: journal.NextUsn,
        };

        struct RawRecord {
            frn: u64,
            parent_frn: u64,
            name: String,
            flags: u8,
        }

        let mut records: Vec<RawRecord> = Vec::with_capacity(65_536);

        loop {
            let mut returned = 0u32;
            let res = unsafe {
                DeviceIoControl(
                    handle.0,
                    FSCTL_ENUM_USN_DATA,
                    Some((&enum_data as *const MFT_ENUM_DATA_V0).cast()),
                    std::mem::size_of::<MFT_ENUM_DATA_V0>() as u32,
                    Some(buffer.as_mut_ptr().cast()),
                    BUF_SIZE as u32,
                    Some(&mut returned),
                    None,
                )
            };

            if res.is_err() || returned <= 8 {
                break;
            }

            // First 8 bytes of output buffer is the next StartFileReferenceNumber
            let next_frn = u64::from_le_bytes(buffer[0..8].try_into().unwrap());
            enum_data.StartFileReferenceNumber = next_frn;

            let mut offset = 8usize;
            while offset + std::mem::size_of::<USN_RECORD_V2>() <= returned as usize {
                let rec = unsafe { &*(buffer.as_ptr().add(offset) as *const USN_RECORD_V2) };
                if rec.RecordLength == 0 {
                    break;
                }

                let name_len_bytes = rec.FileNameLength as usize;
                let name_offset = offset + rec.FileNameOffset as usize;
                if name_offset + name_len_bytes <= returned as usize && name_len_bytes > 0 {
                    let utf16_slice = unsafe {
                        std::slice::from_raw_parts(
                            buffer.as_ptr().add(name_offset) as *const u16,
                            name_len_bytes / 2,
                        )
                    };
                    let name = OsString::from_wide(utf16_slice)
                        .to_string_lossy()
                        .into_owned();

                    let mut flags = 0u8;
                    if (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
                        flags |= EntryFlags::DIR;
                    }
                    if (rec.FileAttributes & FILE_ATTRIBUTE_HIDDEN.0) != 0 {
                        flags |= EntryFlags::HIDDEN;
                    }
                    if (rec.FileAttributes & FILE_ATTRIBUTE_SYSTEM.0) != 0 {
                        flags |= EntryFlags::SYSTEM;
                    }

                    records.push(RawRecord {
                        frn: rec.FileReferenceNumber,
                        parent_frn: rec.ParentFileReferenceNumber,
                        name,
                        flags,
                    });
                }

                offset += rec.RecordLength as usize;
            }

            if let Some(tx) = events {
                if records.len() % 32_768 < 2_048 {
                    let _ = tx.send(IndexEvent::ScanProgress {
                        root: vol.root_path.clone(),
                        count: records.len(),
                    });
                }
            }
        }

        let total = records.len();
        // Two-pass insertion: 1) insert all entries, 2) link parent FileIds via frn_map
        {
            let mut idx = index.write();
            let mut inserted_ids: Vec<(FileId, u64)> = Vec::with_capacity(total);
            for r in &records {
                let id = idx.upsert(volume_idx, r.frn, FileId::NONE, &r.name, 0, 0, r.flags);
                inserted_ids.push((id, r.parent_frn));
            }
            for (id, parent_frn) in inserted_ids {
                if let Some(&parent_id) = idx.frn_map.get(&(volume_idx, parent_frn)) {
                    if parent_id != id {
                        idx.entries[id.0 as usize].parent = parent_id;
                    }
                }
            }
        }

        let elapsed_ms = start.elapsed().as_millis() as u64;
        info!(
            "NTFS MFT indexed {} ({} entries) in {}ms",
            vol.root_path, total, elapsed_ms
        );
        if let Some(tx) = events {
            let _ = tx.send(IndexEvent::ScanFinished {
                root: vol.root_path.clone(),
                count: total,
                elapsed_ms,
                is_ntfs: true,
            });
        }

        Ok((volume_idx, journal.UsnJournalID, journal.NextUsn, total))
    }

    /// Replays only the USN Journal delta since `saved_next_usn` if `saved_journal_id` still matches.
    /// Returns `Ok(new_next_usn)` on success, or `Err` if a full MFT rescan is needed.
    pub fn catch_up_ntfs_volume(
        index: &Arc<RwLock<FileIndex>>,
        vol: &NtfsVolume,
        volume_idx: u16,
        saved_journal_id: u64,
        saved_next_usn: i64,
    ) -> Result<i64> {
        let handle = open_volume_handle(&vol.volume_device_path)?;
        let mut journal = USN_JOURNAL_DATA_V0::default();
        let mut bytes_returned = 0u32;
        unsafe {
            DeviceIoControl(
                handle.0,
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some((&mut journal as *mut USN_JOURNAL_DATA_V0).cast()),
                std::mem::size_of::<USN_JOURNAL_DATA_V0>() as u32,
                Some(&mut bytes_returned),
                None,
            )
        }
        .context("FSCTL_QUERY_USN_JOURNAL failed")?;

        if journal.UsnJournalID != saved_journal_id || saved_next_usn < journal.FirstUsn {
            bail!("USN Journal ID or cursor expired; full MFT scan required");
        }

        let mut cursor = saved_next_usn;
        let mut buffer = vec![0u8; 256 * 1024];
        let reason_mask = USN_REASON_FILE_CREATE
            | USN_REASON_FILE_DELETE
            | USN_REASON_RENAME_NEW_NAME
            | USN_REASON_RENAME_OLD_NAME
            | USN_REASON_DATA_OVERWRITE
            | USN_REASON_DATA_EXTEND
            | USN_REASON_CLOSE;

        while cursor < journal.NextUsn {
            let read_data = READ_USN_JOURNAL_DATA_V0 {
                StartUsn: cursor,
                ReasonMask: reason_mask,
                ReturnOnlyOnClose: 0,
                Timeout: 0,
                BytesToWaitFor: 0,
                UsnJournalID: saved_journal_id,
            };
            let mut returned = 0u32;
            let ok = unsafe {
                DeviceIoControl(
                    handle.0,
                    FSCTL_READ_USN_JOURNAL,
                    Some((&read_data as *const READ_USN_JOURNAL_DATA_V0).cast()),
                    std::mem::size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                    Some(buffer.as_mut_ptr().cast()),
                    buffer.len() as u32,
                    Some(&mut returned),
                    None,
                )
            };
            if ok.is_err() || returned <= 8 {
                break;
            }
            let next_usn = i64::from_le_bytes(buffer[0..8].try_into().unwrap());
            let mut offset = 8usize;
            let mut idx = index.write();
            while offset + std::mem::size_of::<USN_RECORD_V2>() <= returned as usize {
                let rec = unsafe { &*(buffer.as_ptr().add(offset) as *const USN_RECORD_V2) };
                if rec.RecordLength == 0 {
                    break;
                }
                if (rec.Reason & USN_REASON_FILE_DELETE) != 0 {
                    idx.mark_deleted(volume_idx, rec.FileReferenceNumber);
                } else if (rec.Reason & (USN_REASON_FILE_CREATE | USN_REASON_RENAME_NEW_NAME)) != 0
                {
                    let name_len_bytes = rec.FileNameLength as usize;
                    let name_offset = offset + rec.FileNameOffset as usize;
                    if name_offset + name_len_bytes <= returned as usize && name_len_bytes > 0 {
                        let utf16_slice = unsafe {
                            std::slice::from_raw_parts(
                                buffer.as_ptr().add(name_offset) as *const u16,
                                name_len_bytes / 2,
                            )
                        };
                        let name = OsString::from_wide(utf16_slice)
                            .to_string_lossy()
                            .into_owned();
                        let parent_id = idx
                            .frn_map
                            .get(&(volume_idx, rec.ParentFileReferenceNumber))
                            .copied()
                            .unwrap_or(FileId::NONE);
                        let mut flags = 0u8;
                        if (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
                            flags |= EntryFlags::DIR;
                        }
                        if (rec.FileAttributes & FILE_ATTRIBUTE_HIDDEN.0) != 0 {
                            flags |= EntryFlags::HIDDEN;
                        }
                        idx.upsert(
                            volume_idx,
                            rec.FileReferenceNumber,
                            parent_id,
                            &name,
                            0,
                            0,
                            flags,
                        );
                    }
                }
                offset += rec.RecordLength as usize;
            }
            if next_usn <= cursor {
                break;
            }
            cursor = next_usn;
        }

        if let Some(v) = index.write().volumes.get_mut(volume_idx as usize) {
            v.next_usn = cursor;
        }
        info!("USN catch-up on {} complete (next_usn={})", vol.root_path, cursor);
        Ok(cursor)
    }

    /// Spawns a background thread that tails the NTFS USN Journal for real-time updates.
    pub fn spawn_usn_watcher(
        index: Arc<RwLock<FileIndex>>,
        vol: NtfsVolume,
        volume_idx: u16,
        journal_id: u64,
        mut next_usn: i64,
        stop_flag: Arc<AtomicBool>,
        events: Option<Sender<IndexEvent>>,
    ) {
        std::thread::Builder::new()
            .name(format!("azurch-usn-{}", vol.drive_letter))
            .spawn(move || {
                let Ok(handle) = open_volume_handle(&vol.volume_device_path) else {
                    warn!("USN watcher could not open {}", vol.volume_device_path);
                    return;
                };

                let mut buffer = vec![0u8; 64 * 1024];
                let reason_mask = USN_REASON_FILE_CREATE
                    | USN_REASON_FILE_DELETE
                    | USN_REASON_RENAME_NEW_NAME
                    | USN_REASON_RENAME_OLD_NAME
                    | USN_REASON_DATA_OVERWRITE
                    | USN_REASON_DATA_EXTEND
                    | USN_REASON_CLOSE;

                while !stop_flag.load(Ordering::Relaxed) {
                    let read_data = READ_USN_JOURNAL_DATA_V0 {
                        StartUsn: next_usn,
                        ReasonMask: reason_mask,
                        ReturnOnlyOnClose: 0,
                        Timeout: 0,
                        BytesToWaitFor: 0,
                        UsnJournalID: journal_id,
                    };

                    let mut returned = 0u32;
                    let ok = unsafe {
                        DeviceIoControl(
                            handle.0,
                            FSCTL_READ_USN_JOURNAL,
                            Some((&read_data as *const READ_USN_JOURNAL_DATA_V0).cast()),
                            std::mem::size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                            Some(buffer.as_mut_ptr().cast()),
                            buffer.len() as u32,
                            Some(&mut returned),
                            None,
                        )
                    };

                    if ok.is_err() || returned <= 8 {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }

                    let new_next_usn = i64::from_le_bytes(buffer[0..8].try_into().unwrap());
                    let mut offset = 8usize;
                    let mut any_change = false;

                    {
                        let mut idx = index.write();
                        while offset + std::mem::size_of::<USN_RECORD_V2>() <= returned as usize {
                            let rec =
                                unsafe { &*(buffer.as_ptr().add(offset) as *const USN_RECORD_V2) };
                            if rec.RecordLength == 0 {
                                break;
                            }

                            if (rec.Reason & USN_REASON_FILE_DELETE) != 0 {
                                if idx.mark_deleted(volume_idx, rec.FileReferenceNumber) {
                                    any_change = true;
                                }
                            } else if (rec.Reason
                                & (USN_REASON_FILE_CREATE | USN_REASON_RENAME_NEW_NAME))
                                != 0
                            {
                                let name_len_bytes = rec.FileNameLength as usize;
                                let name_offset = offset + rec.FileNameOffset as usize;
                                if name_offset + name_len_bytes <= returned as usize
                                    && name_len_bytes > 0
                                {
                                    let utf16_slice = unsafe {
                                        std::slice::from_raw_parts(
                                            buffer.as_ptr().add(name_offset) as *const u16,
                                            name_len_bytes / 2,
                                        )
                                    };
                                    let name = OsString::from_wide(utf16_slice)
                                        .to_string_lossy()
                                        .into_owned();
                                    let parent_id = idx
                                        .frn_map
                                        .get(&(volume_idx, rec.ParentFileReferenceNumber))
                                        .copied()
                                        .unwrap_or(FileId::NONE);
                                    let mut flags = 0u8;
                                    if (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0 {
                                        flags |= EntryFlags::DIR;
                                    }
                                    if (rec.FileAttributes & FILE_ATTRIBUTE_HIDDEN.0) != 0 {
                                        flags |= EntryFlags::HIDDEN;
                                    }
                                    idx.upsert(
                                        volume_idx,
                                        rec.FileReferenceNumber,
                                        parent_id,
                                        &name,
                                        0,
                                        0,
                                        flags,
                                    );
                                    any_change = true;
                                }
                            } else if (rec.Reason
                                & (USN_REASON_DATA_EXTEND
                                    | USN_REASON_DATA_OVERWRITE
                                    | USN_REASON_CLOSE))
                                != 0
                            {
                                if let Some(&id) = idx.frn_map.get(&(volume_idx, rec.FileReferenceNumber)) {
                                    let full = idx.resolve_path(id);
                                    if let Ok(meta) = std::fs::metadata(&full) {
                                        let sz = if meta.is_dir() { 0 } else { meta.len() };
                                        let mt = meta
                                            .modified()
                                            .ok()
                                            .and_then(|st| st.duration_since(std::time::UNIX_EPOCH).ok())
                                            .map(|d| d.as_secs() as i64)
                                            .unwrap_or(0);
                                        if let Some(e) = idx.entries.get_mut(id.0 as usize) {
                                            e.size = sz;
                                            e.modified_secs = mt;
                                            any_change = true;
                                        }
                                    }
                                }
                            }

                            offset += rec.RecordLength as usize;
                        }

                        if let Some(v) = idx.volumes.get_mut(volume_idx as usize) {
                            v.next_usn = new_next_usn;
                        }
                    }

                    next_usn = new_next_usn;
                    if any_change {
                        debug!("Applied USN journal delta on {}:", vol.drive_letter);
                        if let Some(ref tx) = events {
                            let _ = tx.send(IndexEvent::LiveChange);
                        }
                    }
                }
            })
            .ok();
    }
}

#[cfg(windows)]
pub use imp::*;
