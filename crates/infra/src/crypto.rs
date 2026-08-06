//! 密钥加密：主密钥存于本地文件（app_data_dir/master.key），业务密钥用 AES-256-GCM 加密落盘。
//!
//! 注：原本用系统密钥库（Windows Credential Manager）存主密钥，但该环境密钥库
//! 不跨进程持久化（每次重启读不回），导致每次启动重新生成主密钥、把旧密文全废。
//! 故改用文件保证主密钥跨重启一致。文件位于用户私有 app_data_dir。

use std::path::Path;

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key, Nonce,
};
use anyhow::{anyhow, Result};
use rand::{rngs::OsRng, RngCore};

pub struct Crypto {
    key: [u8; 32],
}

impl Crypto {
    /// 主密钥存于 `path`：存在则读取，不存在则生成 32 字节并写入。
    pub fn init(path: &Path) -> Result<Self> {
        let key = if path.exists() {
            std::fs::read(path).map_err(|e| anyhow!("read master key: {e}"))?
        } else {
            let mut k = [0u8; 32];
            OsRng.fill_bytes(&mut k);
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::write(path, k).map_err(|e| anyhow!("write master key: {e}"))?;
            k.to_vec()
        };
        if key.len() != 32 {
            return Err(anyhow!("master key length != 32"));
        }
        let mut key_arr = [0u8; 32];
        key_arr.copy_from_slice(&key);
        Ok(Self { key: key_arr })
    }

    /// 返回 (ciphertext, nonce)。
    pub fn encrypt(&self, plaintext: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        let ct = cipher
            .encrypt(Nonce::from_slice(&nonce), plaintext)
            .map_err(|e| anyhow!("encrypt: {e}"))?;
        Ok((ct, nonce.to_vec()))
    }

    pub fn decrypt(&self, ciphertext: &[u8], nonce: &[u8]) -> Result<Vec<u8>> {
        let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key));
        cipher
            .decrypt(Nonce::from_slice(nonce), ciphertext)
            .map_err(|e| anyhow!("decrypt: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, process};

    #[test]
    fn roundtrip_and_persist() {
        let path = env::temp_dir().join(format!("agw-master-{}.key", process::id()));
        let _ = fs::remove_file(&path);
        let crypto = Crypto::init(&path).unwrap();
        let (ct, nonce) = crypto.encrypt(b"sk-test-12345").unwrap();
        assert_eq!(crypto.decrypt(&ct, &nonce).unwrap(), b"sk-test-12345");
        // 第二次 init 应读回同一主密钥（持久化），能解开同一密文
        let crypto2 = Crypto::init(&path).unwrap();
        assert_eq!(crypto2.decrypt(&ct, &nonce).unwrap(), b"sk-test-12345");
        let _ = fs::remove_file(&path);
    }
}
