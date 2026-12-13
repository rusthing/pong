//! # HTTP 秘密请求头加密
//!
//! AES-256-GCM，密文格式为 `base64(nonce[12] || ciphertext)`。主密钥只来自
//! `[pong].secret-key`，不进入数据库、VO、日志或报警 payload。

use aes_gcm::aead::{Aead, OsRng};
use aes_gcm::{AeadCore, Aes256Gcm, KeyInit, Nonce};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::OnceLock;

static SECRET_KEY: OnceLock<[u8; 32]> = OnceLock::new();

/// 启动时初始化一次密钥；空值、弱样例或长度错误直接拒绝。
pub fn setup_secret_key(raw_base64: &str) -> anyhow::Result<()> {
    let raw = raw_base64.trim();
    if raw.is_empty() {
        anyhow::bail!("[pong].secret-key 未配置；HTTP 秘密请求头需要 32 字节 base64 密钥");
    }
    if raw == "MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=" {
        anyhow::bail!("禁止使用仓库公开的样例密钥");
    }
    let bytes = STANDARD
        .decode(raw)
        .map_err(|e| anyhow::anyhow!("[pong].secret-key 不是合法 base64: {e}"))?;
    let key: [u8; 32] = bytes
        .try_into()
        .map_err(|_| anyhow::anyhow!("[pong].secret-key 必须为 32 字节（base64 后 44 字符）"))?;
    SECRET_KEY
        .set(key)
        .map_err(|_| anyhow::anyhow!("Pong 秘密密钥重复初始化"))
}

fn cipher() -> anyhow::Result<Aes256Gcm> {
    let key = SECRET_KEY
        .get()
        .ok_or_else(|| anyhow::anyhow!("Pong 秘密密钥未初始化"))?;
    Aes256Gcm::new_from_slice(key).map_err(|_| anyhow::anyhow!("初始化 AES-GCM 密钥失败"))
}

/// 加密明文。
pub fn encrypt(plain: &str) -> anyhow::Result<String> {
    let cipher = cipher()?;
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher
        .encrypt(&nonce, plain.as_bytes())
        .map_err(|_| anyhow::anyhow!("秘密请求头加密失败"))?;
    let mut bytes = nonce.to_vec();
    bytes.extend_from_slice(&ciphertext);
    Ok(STANDARD.encode(bytes))
}

/// 解密密文；密文被篡改或密钥更换时返回错误。
pub fn decrypt(token: &str) -> anyhow::Result<String> {
    let bytes = STANDARD.decode(token.trim())?;
    if bytes.len() <= 12 {
        anyhow::bail!("秘密请求头密文长度不足");
    }
    let (nonce, ciphertext) = bytes.split_at(12);
    let plain = cipher()?
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|_| anyhow::anyhow!("秘密请求头解密失败（密文被修改或主密钥已更换）"))?;
    Ok(String::from_utf8(plain)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_key_length_and_public_example() {
        assert!(setup_secret_key("").is_err());
        assert!(setup_secret_key("c2hvcnQ=").is_err());
        assert!(setup_secret_key("MDEyMzQ1Njc4OWFiY2RlZjAxMjM0NTY3ODlhYmNkZWY=").is_err());
    }

    #[test]
    fn round_trip_and_tamper_detection() {
        // 测试不能修改全局 OnceLock；若其它测试已初始化则只验证加解密可用性。
        let key = STANDARD.encode([7u8; 32]);
        let _ = setup_secret_key(&key);
        let token = encrypt("Bearer super-secret").unwrap();
        assert!(!token.contains("super-secret"));
        assert_eq!(decrypt(&token).unwrap(), "Bearer super-secret");
        let mut bytes = STANDARD.decode(&token).unwrap();
        let last = bytes.last_mut().unwrap();
        *last ^= 1;
        assert!(decrypt(&STANDARD.encode(bytes)).is_err());
    }
}
