//! Keep SHA-256 of the entire PDF as the progress key. A version of the
//! same file can reuse a previous digest, a copy must prove its content.
use anyhow::{Result, ensure};
use reader_app::history::Fingerprint;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, Metadata},
    io::{Read, Seek},
};

#[cfg(windows)]
const LARGE_FILE: u64 = 16 * 1024 * 1024;

pub(super) struct Source {
    file: File,
    before: Metadata,
    #[cfg(windows)]
    version: Option<[u8; 32]>,
}

impl Source {
    pub(super) fn capture(source: &File) -> Option<Self> {
        let before = source.metadata().ok()?;
        #[cfg(windows)]
        if before.len() >= LARGE_FILE
            && let Some(version) = windows::version(source)
            && let Some(file) = windows::reopen(source)
        {
            return Some(Self {
                file,
                before,
                version: Some(version),
            });
        }
        // try_clone shares PDFium's cursor. Only use it synchronously on
        // the document thread, before any other PDFium reads can start.
        Some(Self {
            file: source.try_clone().ok()?,
            before,
            #[cfg(windows)]
            version: None,
        })
    }

    /// Called only after PDFium accepted the password and the first pages.
    pub(super) fn identify(self) -> Option<Fingerprint> {
        #[cfg(windows)]
        if let Some(stamp) = self.version {
            let probe = self.probe().ok()?;
            let version = Sha256::new()
                .chain_update(stamp)
                .chain_update(probe)
                .finalize()
                .into();
            return Some(Fingerprint::Large {
                version,
                probe,
                hash_file: std::sync::Arc::new(move || self.hash()),
            });
        }
        self.hash().ok().map(Fingerprint::Known)
    }

    fn check(&self) -> Result<()> {
        let after = self.file.metadata()?;
        ensure!(
            self.before.len() == after.len() && self.before.modified()? == after.modified()?,
            "读取期间文件已变化"
        );
        #[cfg(windows)]
        if self.version.is_some() {
            ensure!(
                self.version == windows::version(&self.file),
                "读取期间文件已变化"
            );
        }
        Ok(())
    }

    #[cfg(windows)]
    fn probe(&self) -> Result<[u8; 32]> {
        use std::io::SeekFrom;
        let mut file = &self.file;
        let mut buf = [0; 16 * 1024];
        let len = self.before.len();
        let mut hash = Sha256::new().chain_update(len.to_le_bytes());
        for offset in [0, len / 2, len - buf.len() as u64] {
            file.seek(SeekFrom::Start(offset))?;
            file.read_exact(&mut buf)?;
            hash.update(buf.as_slice());
        }
        self.check()?;
        Ok(hash.finalize().into())
    }

    fn hash(&self) -> Result<[u8; 32]> {
        self.check()?;
        let mut file = &self.file;
        file.rewind()?;
        let mut hash = Sha256::new();
        let mut buf = vec![0; 256 * 1024];
        let mut remaining = self.before.len();
        while remaining > 0 {
            let n = remaining.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..n])?;
            hash.update(&buf[..n]);
            remaining -= n as u64;
        }
        self.check()?;
        Ok(hash.finalize().into())
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Win32::{
        Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            FILE_BASIC_INFO, FILE_ID_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx, ReOpenFile,
        },
    };

    pub(super) fn reopen(file: &File) -> Option<File> {
        // SAFETY: ReOpenFile borrows a live handle and returns a new, owned
        // handle to the same object with an independent file pointer.
        unsafe {
            let handle = ReOpenFile(
                file.as_raw_handle(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                0,
            );
            (handle != INVALID_HANDLE_VALUE).then(|| File::from_raw_handle(handle))
        }
    }

    pub(super) fn version(file: &File) -> Option<[u8; 32]> {
        let mut id = FILE_ID_INFO::default();
        let mut info = FILE_BASIC_INFO::default();
        // SAFETY: Each class has a matching, writable output struct of the
        // requested size. The borrowed file is open for both calls.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&raw mut id).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            ) != 0
                && GetFileInformationByHandleEx(
                    file.as_raw_handle(),
                    FileBasicInfo,
                    (&raw mut info).cast(),
                    size_of::<FILE_BASIC_INFO>() as u32,
                ) != 0
        };
        if !ok || info.ChangeTime == 0 || id.FileId.Identifier == [0; 16] {
            return None;
        }
        Some(
            Sha256::new()
                .chain_update(id.VolumeSerialNumber.to_le_bytes())
                .chain_update(id.FileId.Identifier)
                .chain_update(info.CreationTime.to_le_bytes())
                .chain_update(info.LastWriteTime.to_le_bytes())
                .chain_update(info.ChangeTime.to_le_bytes())
                .finalize()
                .into(),
        )
    }
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    use std::io::{SeekFrom, Write};

    #[test]
    fn deferred_reads_use_a_separate_cursor_and_detect_unsampled_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("large.pdf");
        File::create(&path)?.set_len(LARGE_FILE)?;
        let mut reader = File::open(&path)?;
        let modified = reader.metadata()?.modified()?;
        reader.seek(SeekFrom::Start(1234))?;
        let Some(Fingerprint::Large {
            version,
            probe,
            hash_file,
        }) = Source::capture(&reader).and_then(Source::identify)
        else {
            anyhow::bail!("expected an independent file handle");
        };
        assert_eq!(reader.stream_position()?, 1234);
        let expected: [u8; 32] = Sha256::digest(vec![0; LARGE_FILE as usize]).into();
        assert_eq!(hash_file()?, expected);
        assert_eq!(reader.stream_position()?, 1234);

        // Same path, file ID, length, mtime and sampled bytes.
        let mut writer = File::options().write(true).open(&path)?;
        writer.seek(SeekFrom::Start(LARGE_FILE / 4))?;
        writer.write_all(&[1])?;
        writer.set_modified(modified)?;
        drop(writer);
        assert_eq!(reader.metadata()?.modified()?, modified);
        assert!(hash_file().is_err());
        let Some(Fingerprint::Large {
            version: new_version,
            probe: new_probe,
            ..
        }) = Source::capture(&reader).and_then(Source::identify)
        else {
            anyhow::bail!("expected a new version");
        };
        assert_ne!(version, new_version);
        assert_eq!(probe, new_probe);
        Ok(())
    }
}
