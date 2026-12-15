// SPDX-License-Identifier: GPL-3.0-or-later

use zeroize::{Zeroize, Zeroizing};

use super::Error;

pub type Secret = Zeroizing<[u8; 32]>;

#[cfg(windows)]
mod cng {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::*;
    use zeroize::Zeroizing;

    use super::Error;

    struct Algorithm(BCRYPT_ALG_HANDLE);
    impl Drop for Algorithm {
        fn drop(&mut self) { unsafe { BCryptCloseAlgorithmProvider(self.0, 0); } }
    }

    pub(super) struct Aes {
        key: BCRYPT_KEY_HANDLE,
        _object: Zeroizing<Vec<u8>>,
        _algorithm: Algorithm,
    }
    impl Drop for Aes {
        fn drop(&mut self) { unsafe { BCryptDestroyKey(self.key); } }
    }

    impl Aes {
        pub(super) fn new(bytes: &[u8; 32], cbc: bool) -> Result<Self, Error> {
            let mut handle = null_mut();
            if unsafe { BCryptOpenAlgorithmProvider(&mut handle, BCRYPT_AES_ALGORITHM, null(), 0) } != 0 {
                return Err(Error::Unavailable);
            }
            let algorithm = Algorithm(handle);
            let mode = if cbc { BCRYPT_CHAIN_MODE_CBC } else { BCRYPT_CHAIN_MODE_ECB };
            let mut size = 0_u32;
            let mut written = 0;
            let success = unsafe {
                // Both CNG mode names have fifteen UTF-16 characters and a terminating zero.
                BCryptSetProperty(handle, BCRYPT_CHAINING_MODE, mode.cast(), 32, 0) == 0
                    && BCryptGetProperty(handle, BCRYPT_OBJECT_LENGTH, (&mut size as *mut u32).cast(), 4, &mut written, 0) == 0
            };
            if !success || written != 4 || !(1..=64 * 1024).contains(&size) { return Err(Error::Unavailable); }
            let mut object = Zeroizing::new(vec![0; size as usize]);
            let mut key = null_mut();
            if unsafe { BCryptGenerateSymmetricKey(handle, &mut key, object.as_mut_ptr(), size, bytes.as_ptr(), 32, 0) } != 0 {
                return Err(Error::Unavailable);
            }
            Ok(Self { key, _object: object, _algorithm: algorithm })
        }

        pub(super) fn decrypt(&self, input: &[u8], result: &mut [u8], iv: Option<&mut [u8; 16]>) -> Result<(), Error> {
            if input.len() != result.len() || input.is_empty() || input.len() % 16 != 0 { return Err(Error::Damaged); }
            let (iv_ptr, iv_len) = iv.map_or((null_mut(), 0), |value| (value.as_mut_ptr(), 16));
            let size = u32::try_from(input.len()).map_err(|_| Error::TooLarge)?;
            let mut wrote = 0;
            let status = unsafe { BCryptDecrypt(self.key, input.as_ptr(), size, null(), iv_ptr, iv_len,
                result.as_mut_ptr(), size, &mut wrote, 0) };
            if status != 0 || wrote != size { return Err(Error::Damaged); }
            Ok(())
        }
    }
}

#[cfg(windows)]
pub(super) fn unwrap(key: &[u8; 32], encrypted: &[u8; 40]) -> Result<Option<Secret>, Error> {
    // RFC 3394 inverse transform. CNG provides AES; only the standardized wrap framing is local.
    let aes = cng::Aes::new(key, false)?;
    let mut a = Zeroizing::new(encrypted[..8].try_into().unwrap_or([0_u8; 8]));
    let mut result = Zeroizing::new([0; 32]);
    result.copy_from_slice(&encrypted[8..]);
    let mut input = Zeroizing::new([0_u8; 16]);
    let mut output = Zeroizing::new([0_u8; 16]);
    for round in (0_u64..6).rev() {
        for i in (0..4).rev() {
            let t = (round * 4 + i as u64 + 1).to_be_bytes();
            for j in 0..8 { input[j] = a[j] ^ t[j]; }
            input[8..].copy_from_slice(&result[8 * i..8 * (i + 1)]);
            aes.decrypt(&input[..], &mut output[..], None)?;
            a.copy_from_slice(&output[..8]);
            result[8 * i..8 * (i + 1)].copy_from_slice(&output[8..]);
        }
    }
    if a.iter().fold(0, |remainder, byte| remainder | (byte ^ 0xa6)) != 0 {
        result.zeroize();
        return Ok(None);
    }
    Ok(Some(result))
}

#[cfg(windows)]
pub(super) fn cbc(key: &[u8; 32], encrypted: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let aes = cng::Aes::new(key, true)?;
    let mut output = Zeroizing::new(vec![0; encrypted.len()]);
    let mut iv = [0; 16];
    aes.decrypt(encrypted, &mut output, Some(&mut iv))?;
    Ok(output)
}

#[cfg(not(windows))]
pub(super) fn unwrap(_: &[u8; 32], _: &[u8; 40]) -> Result<Option<Secret>, Error> { Err(Error::Unsupported) }

#[cfg(not(windows))]
pub(super) fn cbc(_: &[u8; 32], _: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> { Err(Error::Unsupported) }

const BLOCK_BYTES: usize = 256 * 1024;

pub(super) struct Cbc {
    #[cfg(windows)]
    aes: cng::Aes,
    iv: [u8; 16],
}

impl Cbc {
    pub(super) fn new(key: &[u8; 32]) -> Result<Self, Error> {
        #[cfg(windows)]
        { Ok(Self { aes: cng::Aes::new(key, true)?, iv: [0; 16] }) }
        #[cfg(not(windows))]
        { let _ = key; Err(Error::Unsupported) }
    }

    pub(super) fn decrypt(&mut self, input: &[u8], output: &mut [u8]) -> Result<(), Error> {
        #[cfg(windows)]
        {
            self.aes.decrypt(input, output, Some(&mut self.iv))?;
            self.iv.copy_from_slice(&input[input.len() - 16..]);
            Ok(())
        }
        #[cfg(not(windows))]
        { let _ = (input, output, &self.iv); Err(Error::Unsupported) }
    }
}

pub(super) fn cbc_in_place(key: &[u8; 32], data: &mut [u8]) -> Result<(), Error> {
    let mut cipher = Cbc::new(key)?;
    let mut block = Zeroizing::new(vec![0; BLOCK_BYTES.min(data.len())]);
    for encrypted in data.chunks_mut(BLOCK_BYTES) {
        let plain = &mut block[..encrypted.len()];
        cipher.decrypt(encrypted, plain)?;
        encrypted.copy_from_slice(plain);
    }
    Ok(())
}
