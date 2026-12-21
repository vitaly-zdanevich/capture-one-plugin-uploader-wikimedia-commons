//! Opt-in login storage. Retrieve secrets only inside Rust, never into the form.
use anyhow::Result;

#[cfg(any(windows, target_os = "macos"))]
const SERVICE: &str = "Capture One Commons Uploader";

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use security_framework::passwords::{
        PasswordOptions, delete_generic_password, generic_password, set_generic_password,
    };

    pub fn save(user: &str, password: &str) -> Result<()> {
        Ok(set_generic_password(SERVICE, user, password.as_bytes())?)
    }

    pub fn read(user: &str) -> Result<String> {
        Ok(String::from_utf8(generic_password(
            PasswordOptions::new_generic_password(SERVICE, user),
        )?)?)
    }

    pub fn forget(user: &str) -> Result<()> {
        match delete_generic_password(SERVICE, user) {
            Err(e) if e.code() == -25300 => Ok(()), // errSecItemNotFound
            other => Ok(other?),
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows_sys::Win32::Security::Credentials::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn target(user: &str) -> Vec<u16> {
        wide(&format!("{SERVICE}/{user}"))
    }

    pub fn save(user: &str, password: &str) -> Result<()> {
        let mut target = target(user);
        let mut name = wide(user);
        let mut bytes = password.as_bytes().to_owned();
        let entry = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            TargetName: target.as_mut_ptr(),
            UserName: name.as_mut_ptr(),
            CredentialBlob: bytes.as_mut_ptr(),
            CredentialBlobSize: bytes.len().try_into()?,
            ..Default::default()
        };
        // SAFETY: all referenced buffers live through this synchronous call.
        if unsafe { CredWriteW(&entry, 0) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(())
    }

    pub fn read(user: &str) -> Result<String> {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: CredReadW returns one allocation owned by the caller on success.
        if unsafe { CredReadW(target(user).as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        // SAFETY: copy the returned blob before freeing the owner exactly once.
        let data = unsafe {
            let entry = &*ptr;
            let bytes = if entry.CredentialBlobSize == 0 {
                vec![]
            } else {
                std::slice::from_raw_parts(entry.CredentialBlob, entry.CredentialBlobSize as usize)
                    .to_vec()
            };
            CredFree(ptr.cast());
            bytes
        };
        Ok(String::from_utf8(data)?)
    }

    pub fn forget(user: &str) -> Result<()> {
        // SAFETY: the target string is NUL-terminated for the duration of the call.
        if unsafe { CredDeleteW(target(user).as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(1168) {
                return Err(error.into());
            }
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::*;
    pub fn save(_: &str, _: &str) -> Result<()> {
        anyhow::bail!("No supported credential store.")
    }
    pub fn read(_: &str) -> Result<String> {
        anyhow::bail!("No supported credential store.")
    }
    pub fn forget(_: &str) -> Result<()> {
        Ok(())
    }
}

pub use platform::{forget, read, save};
