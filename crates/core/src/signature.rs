//! Asks Windows whether a program's digital signature is valid. Windows only
//! reads the file for this, and Basira tells it not to use the internet.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// The file is exactly as its maker signed it, and Windows trusts the maker.
    Valid,
    /// The file was changed after it was signed.
    Changed,
    /// The certificate was withdrawn or is on Windows' own list of bad ones.
    Withdrawn,
    /// Signed, but Windows doesn't know or trust the maker.
    Untrusted,
    /// Neither the file nor Windows' lists hold a signature.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    pub trust: Trust,
    /// The name in the certificate.
    pub signer: Option<String>,
    /// Windows signs many of its own files in separate lists, not in the file.
    pub from_catalog: bool,
}

impl Signature {
    pub fn is_valid(&self) -> bool {
        self.trust == Trust::Valid
    }

    pub fn sentence(&self) -> String {
        let who = self.signer.as_deref().unwrap_or("an unnamed maker");
        match self.trust {
            Trust::Valid if self.from_catalog => {
                format!(
                    "Windows' own list confirms that this file comes from {who} and is unchanged."
                )
            }
            Trust::Valid => {
                format!(
                    "It has a valid digital signature from {who}, and it is unchanged since then. Basira did not ask online whether the certificate was withdrawn."
                )
            }
            Trust::Changed => {
                format!("Its signature names {who}, but the file was changed after it was signed.")
            }
            Trust::Withdrawn => {
                format!(
                    "Its signature names {who}, but Windows no longer accepts that certificate."
                )
            }
            Trust::Untrusted => {
                format!("Its signature names {who}, but Windows can't confirm who that is.")
            }
            Trust::Missing => {
                "It has no digital signature, so the file doesn't prove who made it.".into()
            }
        }
    }
}

#[cfg(not(windows))]
pub fn check(_: &Path) -> Option<Signature> {
    None
}

/// `None` when Windows gives no clear answer.
#[cfg(windows)]
pub fn check(path: &Path) -> Option<Signature> {
    windows::check(path)
}

#[cfg(windows)]
mod windows {
    use super::{Signature, Trust};
    use std::fs::File;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::Catalog::{
        CATALOG_INFO, CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
        CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
        CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext,
    };
    use windows_sys::Win32::Security::Cryptography::{
        CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
    };
    use windows_sys::Win32::Security::WinTrust::*;
    use windows_sys::w;

    const NO_SIGNATURE: u32 = 0x800B_0100;
    const FORM_UNKNOWN: u32 = 0x800B_0003;
    const PROVIDER_UNKNOWN: u32 = 0x800B_0001;
    const BAD_DIGEST: u32 = 0x8009_6010;
    const REVOKED: u32 = 0x800B_010C;
    const DISTRUSTED: u32 = 0x800B_0111;
    const EXPIRED: u32 = 0x800B_0101;
    const UNTRUSTED_ROOT: u32 = 0x800B_0109;
    const CHAINING: u32 = 0x800B_010A;
    const UNTRUSTED_TEST_ROOT: u32 = 0x800B_010D;
    const WRONG_USAGE: u32 = 0x800B_0110;
    const SUBJECT_NOT_TRUSTED: u32 = 0x800B_0004;

    fn wide(text: &std::ffi::OsStr) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }

    pub fn check(path: &Path) -> Option<Signature> {
        // Windows wants a full path here.
        let full = std::path::absolute(path).ok()?;
        let name = wide(full.as_os_str());
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: name.as_ptr(),
            ..Default::default()
        };
        let choice = WINTRUST_DATA_0 { pFile: &mut file };
        let (code, signer) = verify(WTD_CHOICE_FILE, choice);
        let trust = match code {
            NO_SIGNATURE | FORM_UNKNOWN | PROVIDER_UNKNOWN => {
                return Some(in_catalog(&full, &name).unwrap_or(Signature {
                    trust: Trust::Missing,
                    signer: None,
                    from_catalog: false,
                }));
            }
            code => trust(code)?,
        };
        Some(Signature {
            trust,
            signer,
            from_catalog: false,
        })
    }

    fn trust(code: u32) -> Option<Trust> {
        Some(match code {
            0 => Trust::Valid,
            BAD_DIGEST => Trust::Changed,
            REVOKED | DISTRUSTED => Trust::Withdrawn,
            EXPIRED | UNTRUSTED_ROOT | CHAINING | UNTRUSTED_TEST_ROOT | WRONG_USAGE
            | SUBJECT_NOT_TRUSTED => Trust::Untrusted,
            _ => return None,
        })
    }

    /// Returns Windows' answer and the name in the certificate.
    fn verify(kind: u32, choice: WINTRUST_DATA_0) -> (u32, Option<String>) {
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_NONE,
            dwUnionChoice: kind,
            Anonymous: choice,
            dwStateAction: WTD_STATEACTION_VERIFY,
            // Both keep Windows from going online.
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE,
            ..Default::default()
        };
        // SAFETY: `data` and all it points to live until the state is closed below,
        // and no window is ever shown.
        unsafe {
            let code = WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
            let signer = signer(data.hWVTStateData);
            data.dwStateAction = WTD_STATEACTION_CLOSE;
            WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
            (code as u32, signer)
        }
    }

    /// # Safety
    /// `state` must be null or come from a check that isn't closed yet.
    unsafe fn signer(state: windows_sys::Win32::Foundation::HANDLE) -> Option<String> {
        if state.is_null() {
            return None;
        }
        // SAFETY: each pointer is tested before it is used, and Windows keeps them
        // valid until the state is closed.
        unsafe {
            let provider = WTHelperProvDataFromStateData(state);
            if provider.is_null() {
                return None;
            }
            let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
            if signer.is_null() {
                return None;
            }
            let certificate = WTHelperGetProvCertFromChain(signer, 0);
            if certificate.is_null() || (*certificate).pCert.is_null() {
                return None;
            }
            let mut name = [0u16; 256];
            let length = CertGetNameStringW(
                (*certificate).pCert,
                CERT_NAME_SIMPLE_DISPLAY_TYPE,
                0,
                null(),
                name.as_mut_ptr(),
                name.len() as u32,
            );
            let text = String::from_utf16_lossy(name.get(..(length as usize).checked_sub(1)?)?);
            (!text.trim().is_empty()).then(|| text.trim().to_owned())
        }
    }

    /// Looks for the file's hash in the lists that Windows keeps.
    fn in_catalog(path: &Path, name: &[u16]) -> Option<Signature> {
        let file = File::open(path).ok()?;
        let handle = file.as_raw_handle();
        // SAFETY: the buffers outlive the calls, and every context is released once.
        unsafe {
            let mut admin = 0isize;
            if CryptCATAdminAcquireContext2(&mut admin, null(), w!("SHA256"), null(), 0) == 0 {
                return None;
            }
            let mut hash = [0u8; 64];
            let mut size = hash.len() as u32;
            let hashed = CryptCATAdminCalcHashFromFileHandle2(
                admin,
                handle,
                &mut size,
                hash.as_mut_ptr(),
                0,
            ) != 0;
            let mut found = None;
            if hashed {
                let entry =
                    CryptCATAdminEnumCatalogFromHash(admin, hash.as_ptr(), size, 0, null_mut());
                if entry != 0 {
                    let mut info = CATALOG_INFO {
                        cbStruct: size_of::<CATALOG_INFO>() as u32,
                        ..Default::default()
                    };
                    if CryptCATCatalogInfoFromContext(entry, &mut info, 0) != 0 {
                        let tag: String = hash[..size as usize]
                            .iter()
                            .map(|b| format!("{b:02X}"))
                            .collect();
                        let tag: Vec<u16> = tag.encode_utf16().chain([0]).collect();
                        let mut catalog = WINTRUST_CATALOG_INFO {
                            cbStruct: size_of::<WINTRUST_CATALOG_INFO>() as u32,
                            pcwszCatalogFilePath: info.wszCatalogFile.as_ptr(),
                            pcwszMemberTag: tag.as_ptr(),
                            pcwszMemberFilePath: name.as_ptr(),
                            hMemberFile: handle,
                            pbCalculatedFileHash: hash.as_mut_ptr(),
                            cbCalculatedFileHash: size,
                            hCatAdmin: admin,
                            ..Default::default()
                        };
                        let choice = WINTRUST_DATA_0 {
                            pCatalog: &mut catalog,
                        };
                        let (code, signer) = verify(WTD_CHOICE_CATALOG, choice);
                        found = trust(code).map(|trust| Signature {
                            trust,
                            signer,
                            from_catalog: true,
                        });
                    }
                    CryptCATAdminReleaseCatalogContext(admin, entry, 0);
                }
            }
            CryptCATAdminReleaseContext(admin, 0);
            found
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::testfiles::Pe;

    #[test]
    fn windows_files_are_valid_and_changed_ones_are_not() {
        let windows = std::env::var_os("SystemRoot").unwrap();
        let system = Path::new(&windows).join("System32");
        // Signed in Windows' own lists, not in the file.
        let notepad = check(&system.join("cmd.exe")).unwrap();
        assert_eq!(notepad.trust, Trust::Valid);
        assert!(notepad.signer.unwrap().contains("Microsoft"));

        // A file with a signature inside, then the same with one byte changed.
        let inside = ["ntdll.dll", "kernel32.dll", "ntoskrnl.exe"]
            .map(|n| system.join(n))
            .into_iter()
            .find(|p| check(p).is_some_and(|s| s.is_valid() && !s.from_catalog));
        if let Some(inside) = inside {
            let dir = tempfile::tempdir().unwrap();
            let copy = dir.path().join("copy.bin");
            let mut data = std::fs::read(inside).unwrap();
            let middle = data.len() / 2;
            data[middle] ^= 0xff;
            std::fs::write(&copy, data).unwrap();
            assert_eq!(check(&copy).unwrap().trust, Trust::Changed);
        }
    }

    #[test]
    fn a_file_without_a_signature_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tool.exe");
        std::fs::write(&path, Pe::default().build()).unwrap();
        assert_eq!(check(&path).unwrap().trust, Trust::Missing);
        assert_eq!(check(&dir.path().join("none.exe")), None);
    }
}
