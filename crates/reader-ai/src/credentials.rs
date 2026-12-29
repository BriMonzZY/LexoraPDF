use anyhow::{Context, Result, ensure};
use reader_app::settings::CredentialStore;
use std::{
    fs,
    io::{ErrorKind, Write},
    path::PathBuf,
};
use zeroize::Zeroizing;

#[derive(Default)]
pub struct Vault;

fn directory() -> Result<PathBuf> {
    Ok(std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .context("missing application data directory")?
        .join("LexoraPDF")
        .join("credentials"))
}

fn resolve(reference: &str) -> Result<PathBuf> {
    // Never allow a modified database to redirect reads/deletes to another file.
    let id = reference
        .strip_prefix("key-")
        .and_then(|s| s.strip_suffix(".dpapi"));
    ensure!(
        id.is_some_and(|s| s.len() == 20 && s.bytes().all(|b| b.is_ascii_alphanumeric())),
        "invalid credential reference"
    );
    Ok(directory()?.join(reference))
}

impl CredentialStore for Vault {
    fn read(&self, base: &str, reference: &str) -> Result<Zeroizing<String>> {
        let path = resolve(reference)?;
        ensure!(
            fs::metadata(&path)?.len() <= 64 * 1024,
            "invalid credential size"
        );
        let bytes = dpapi(&fs::read(path)?, base, false)?;
        Ok(Zeroizing::new(std::str::from_utf8(&bytes)?.to_owned()))
    }

    fn write(&self, base: &str, key: &str) -> Result<String> {
        let data = dpapi(key.as_bytes(), base, true)?;
        let dir = directory()?;
        fs::create_dir_all(&dir)?;
        let mut file = tempfile::Builder::new()
            .prefix("key-")
            .rand_bytes(20)
            .suffix(".dpapi")
            .tempfile_in(dir)?;
        file.write_all(&data)?;
        file.as_file().sync_all()?;
        let (_, path) = file.keep()?;
        Ok(path.file_name().unwrap().to_string_lossy().into_owned())
    }

    fn delete(&self, reference: &str) -> Result<()> {
        match fs::remove_file(resolve(reference)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
fn dpapi(data: &[u8], base: &str, protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;

    fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into()?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    }
    let input = blob(data)?;
    // Bind decryption to this exact canonical service root, including its path.
    let entropy = blob(base.as_bytes())?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: both borrowed blobs are read-only and valid for the duration of
    // the call. With no machine flag DPAPI uses the current Windows user.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    ensure!(ok != 0 && !output.pbData.is_null(), "DPAPI failed");
    // SAFETY: DPAPI allocated exactly cbData bytes with LocalAlloc on success.
    // Clear the original allocation before releasing it, including on decrypt.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

#[cfg(not(windows))]
fn dpapi(_: &[u8], _: &str, _: bool) -> Result<Zeroizing<Vec<u8>>> {
    anyhow::bail!("remembering a key requires Windows DPAPI")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_untrusted_filenames() {
        for name in [
            "../history.sqlite3",
            "key-../../file.dpapi",
            "a",
            "C:\\file.dpapi",
        ] {
            assert!(resolve(name).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_key_is_sealed_and_bound_to_a_service() -> Result<()> {
        let base = "https://example.test/v1";
        let value = b"credential-test-value";
        let sealed = dpapi(value, base, true)?;
        assert!(!sealed.windows(value.len()).any(|s| s == value));
        assert_eq!(&**dpapi(&sealed, base, false)?, value);
        assert!(dpapi(&sealed, "https://example.test/v2", false).is_err());
        Ok(())
    }
}
