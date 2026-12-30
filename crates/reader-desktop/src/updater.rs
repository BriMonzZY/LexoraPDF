//! Replace only the two runtime files. Windows permits renaming a mapped
//! executable on the same volume, but not overwriting or deleting its image.
use reader_ai::updates::Package;
use std::{
    env,
    fs::{self, File},
    io::{self, Cursor, Read, Seek, SeekFrom},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
    process::{self, Command},
};
use tempfile::TempDir;
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_DELETE_ON_CLOSE, GetFileVersionInfoSizeW,
        GetFileVersionInfoW, VerQueryValueW,
    },
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

const EXE: &str = "LexoraPDF.exe";
const DLL: &str = "pdfium.dll";
const PREFIX: &str = ".lexora-update-";
const SUFFIX_LEN: usize = 12;
const HANDOFF: &str = "LEXORA_UPDATE_BACKUP";
const INVALID: &str = "更新包内容或版本不匹配。";
const WRITE: &str = "无法写入程序目录，请检查权限和可用空间。";
const REPLACE: &str = "替换失败，请关闭其他阅读器窗口后重试。";

pub struct Staged {
    dir: TempDir,
    version: String,
}

pub fn stage(package: Package) -> Result<Staged, &'static str> {
    let exe = env::current_exe().map_err(|_| WRITE)?;
    let dir = tempfile::Builder::new()
        .prefix(&format!("{PREFIX}{}-", process::id()))
        .rand_bytes(SUFFIX_LEN)
        .tempdir_in(exe.parent().ok_or(WRITE)?)
        .map_err(|_| WRITE)?;
    unpack(&package, dir.path())?;
    if !matches_version(&dir.path().join(EXE), &package.version) {
        return Err(INVALID);
    }
    Ok(Staged {
        dir,
        version: package.version,
    })
}

fn unpack(package: &Package, dir: &Path) -> Result<(), &'static str> {
    let mut archive = zip::ZipArchive::new(Cursor::new(&package.bytes)).map_err(|_| INVALID)?;
    let prefix = [
        "LexoraPDF-x64/".to_owned(),
        format!("LexoraPDF_{}_x64/", package.version),
        String::new(),
    ]
    .into_iter()
    .find(|prefix| archive.index_for_name(&format!("{prefix}{EXE}")).is_some())
    .ok_or(INVALID)?;
    // Neither output paths nor the list of files to replace come from the ZIP.
    for name in [EXE, DLL] {
        let entry = archive
            .by_name(&format!("{prefix}{name}"))
            .map_err(|_| INVALID)?;
        let size = entry.size();
        if !entry.is_file() || !(1..=160 * 1024 * 1024).contains(&size) {
            return Err(INVALID);
        }
        let path = dir.join(name);
        let mut file = File::create_new(&path).map_err(|_| WRITE)?;
        if io::copy(&mut entry.take(size + 1), &mut file).map_err(|_| INVALID)? != size {
            return Err(INVALID);
        }
        file.sync_all().map_err(|_| WRITE)?;
        drop(file);
        check_x64(&path, name == DLL).map_err(|_| INVALID)?;
    }
    Ok(())
}

fn check_x64(path: &Path, dll: bool) -> io::Result<()> {
    let mut file = File::open(path)?;
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    file.seek(SeekFrom::Start(offset.into()))?;
    let mut pe = [0; 26];
    file.read_exact(&mut pe)?;
    if &dos[..2] != b"MZ"
        || &pe[..6] != b"PE\0\0\x64\x86"
        || (pe[23] & 0x20 != 0) != dll
        || pe[24..] != [0x0b, 0x02]
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

// Read the same string table emitted by resources/LexoraPDF.rc without loading code.
fn matches_version(path: &Path, version: &str) -> bool {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if size == 0 || size > 1024 * 1024 {
            return false;
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0 {
            return false;
        }
        let matches = |key: &str, expected: &str| {
            let query: Vec<u16> = format!(r"\StringFileInfo\040904B0\{key}")
                .encode_utf16()
                .chain([0])
                .collect();
            let mut value = std::ptr::null_mut();
            let mut len = 0;
            if VerQueryValueW(data.as_ptr().cast(), query.as_ptr(), &mut value, &mut len) == 0
                || value.is_null()
                || len == 0
            {
                return false;
            }
            // VerQueryValueW must return an aligned UTF-16 string inside the live block.
            let offset = value.addr().wrapping_sub(data.as_ptr().addr());
            if !value.cast::<u16>().is_aligned()
                || offset.saturating_add(len as usize * 2) > size as usize
            {
                return false;
            }
            std::slice::from_raw_parts(value.cast::<u16>(), len as usize)
                .strip_suffix(&[0])
                .is_some_and(|s| s.iter().copied().eq(expected.encode_utf16()))
        };
        matches("OriginalFilename", EXE) && matches("ProductVersion", version)
    }
}

impl Staged {
    pub fn install(self, document: Option<&Path>) -> Result<(), &'static str> {
        let exe = env::current_exe().map_err(|_| WRITE)?;
        let root = exe.parent().ok_or(WRITE)?;
        // Serialize the short swap even when two reader processes downloaded the same release.
        let _lock = File::options()
            .write(true)
            .create_new(true)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(root.join(".lexora-update.lock"))
            .map_err(|_| REPLACE)?;
        if !matches_version(&exe, env!("CARGO_PKG_VERSION")) {
            return Err("程序文件已经变更，请重启后检查更新。");
        }
        let backup = self.dir.path().file_name().ok_or(WRITE)?.to_owned();
        swap(self.dir, &exe, || {
            Command::new(&exe)
                .args(document)
                .env(HANDOFF, backup)
                .spawn()?;
            Ok(())
        })?;
        update_registration(root, &self.version);
        Ok(())
    }
}

fn swap(
    dir: TempDir,
    exe: &Path,
    launch: impl FnOnce() -> io::Result<()>,
) -> Result<(), &'static str> {
    let targets = [(EXE, exe.to_owned()), (DLL, exe.with_file_name(DLL))];
    let mut moved = 0;
    let replace = || {
        for (name, target) in &targets {
            let meta = target.symlink_metadata()?;
            if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            fs::rename(target, dir.path().join(format!("{name}.old")))?;
            moved += 1;
        }
        // Publish the entry point last, with its matching DLL already in place.
        for (name, target) in targets.iter().rev() {
            fs::rename(dir.path().join(name), target)?;
        }
        launch()
    };
    if replace().is_err() {
        let mut restored = true;
        for (name, target) in targets[..moved].iter().rev() {
            restored &= fs::rename(dir.path().join(format!("{name}.old")), target).is_ok();
        }
        if !restored {
            // Never discard the only copy of the original if the OS also blocks rollback.
            let _ = dir.keep();
            return Err("还原失败，旧文件保留在程序目录的 .lexora-update- 文件夹中。");
        }
        return Err(REPLACE);
    }
    // The new process removes the old images once this reader has saved progress and exited.
    let _ = dir.keep();
    Ok(())
}

fn update_registration(root: &Path, version: &str) {
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LexoraPDF";
    if let Ok(key) = windows_registry::CURRENT_USER
        .options()
        .read()
        .write()
        .open(KEY)
        && let Ok(location) = key.get_string("InstallLocation")
        && let Ok(installed) = fs::canonicalize(location)
        && fs::canonicalize(root).is_ok_and(|p| p == installed)
    {
        let _ = key.set_string("DisplayVersion", version);
    }
}

pub fn finish_restart() {
    let Ok(name) = env::var(HANDOFF) else { return };
    let Some((pid, suffix)) = name.strip_prefix(PREFIX).and_then(|s| s.split_once('-')) else {
        return;
    };
    let Ok(pid) = pid.parse::<u32>() else { return };
    if suffix.len() != SUFFIX_LEN || !suffix.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return;
    }
    let Ok(exe) = env::current_exe() else { return };
    let backup = exe.with_file_name(name);
    if !backup
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    {
        return;
    }
    unsafe {
        let parent = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !parent.is_null() {
            WaitForSingleObject(parent, 15_000);
            CloseHandle(parent);
        }
    }
    for file in [EXE, DLL] {
        let _ = fs::remove_file(backup.join(format!("{file}.old")));
    }
    let _ = fs::remove_dir(backup);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn binaries() -> (TempDir, TempDir) {
        let root = tempfile::tempdir().unwrap();
        let stage = tempfile::tempdir_in(&root).unwrap();
        for name in [EXE, DLL] {
            fs::write(root.path().join(name), b"old").unwrap();
            fs::write(stage.path().join(name), b"new").unwrap();
        }
        (root, stage)
    }

    #[test]
    fn restores_both_binaries_if_the_new_process_cannot_start() {
        let (root, stage) = binaries();
        let exe = root.path().join(EXE);
        let dll = root.path().join(DLL);
        let result = swap(stage, &exe, || {
            assert_eq!(fs::read(&exe)?, b"new");
            assert_eq!(fs::read(&dll)?, b"new");
            Err(io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(result, Err(REPLACE));
        assert_eq!(fs::read(exe).unwrap(), b"old");
        assert_eq!(fs::read(dll).unwrap(), b"old");
    }

    #[test]
    fn restores_the_executable_when_pdfium_is_locked() {
        let (root, stage) = binaries();
        let exe = root.path().join(EXE);
        let dll = root.path().join(DLL);
        let guard = File::options().read(true).share_mode(0).open(&dll).unwrap();
        assert_eq!(
            swap(stage, &exe, || panic!("should not start")),
            Err(REPLACE)
        );
        drop(guard);
        assert_eq!(fs::read(exe).unwrap(), b"old");
        assert_eq!(fs::read(dll).unwrap(), b"old");
    }

    #[test]
    fn rejects_incomplete_archives_and_never_uses_zip_paths_as_destinations() {
        let root = tempfile::tempdir().unwrap();
        let stage = tempfile::tempdir_in(&root).unwrap();
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["../outside.txt", "LexoraPDF-x64/LexoraPDF.exe"] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(b"invalid").unwrap();
        }
        let package = Package {
            version: "1.0.0".into(),
            bytes: zip.finish().unwrap().into_inner(),
        };
        assert_eq!(unpack(&package, stage.path()), Err(INVALID));
        assert!(!root.path().join("outside.txt").exists());
    }
}
