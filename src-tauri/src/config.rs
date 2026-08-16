use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, fs, io::Write, path::PathBuf};
use thiserror::Error;

const CONFIG_VERSION: u8 = 1;
const HARD_CODED_SECRET: &str = "forward-in-tray::cyvadra::2026::local-credential-key";
const NONCE_BYTES: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortMapping {
    pub id: String,
    pub local_port: u16,
    pub remote_port: u16,
}

impl Default for PortMapping {
    fn default() -> Self {
        Self {
            id: "default".to_owned(),
            local_port: 5173,
            remote_port: 5173,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub host: String,
    pub ssh_port: u16,
    pub username: String,
    pub password: String,
    pub mappings: Vec<PortMapping>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            host: String::new(),
            ssh_port: 22,
            username: "root".to_owned(),
            password: String::new(),
            mappings: vec![PortMapping::default()],
        }
    }
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.host.trim().is_empty() {
            return Err(ConfigError::Invalid("请输入服务器地址".to_owned()));
        }
        if self.username.trim().is_empty() {
            return Err(ConfigError::Invalid("请输入用户名".to_owned()));
        }
        if self.password.is_empty() {
            return Err(ConfigError::Invalid("请输入密码".to_owned()));
        }
        if self.ssh_port == 0 {
            return Err(ConfigError::Invalid(
                "SSH 端口必须在 1 到 65535 之间".to_owned(),
            ));
        }
        if self.mappings.is_empty() {
            return Err(ConfigError::Invalid("请至少添加一条端口转发".to_owned()));
        }

        let mut local_ports = HashSet::new();
        for mapping in &self.mappings {
            if mapping.local_port == 0 || mapping.remote_port == 0 {
                return Err(ConfigError::Invalid(
                    "本地和远程端口必须在 1 到 65535 之间".to_owned(),
                ));
            }
            if !local_ports.insert(mapping.local_port) {
                return Err(ConfigError::Invalid(format!(
                    "本地端口 {} 重复",
                    mapping.local_port
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EncryptedConfig {
    version: u8,
    nonce: String,
    ciphertext: String,
}

#[derive(Debug)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn exists(&self) -> bool {
        self.path.is_file()
    }

    pub fn load(&self) -> Result<AppConfig, ConfigError> {
        let bytes = fs::read(&self.path)?;
        decrypt_config(&bytes, HARD_CODED_SECRET)
    }

    pub fn save(&self, config: &AppConfig) -> Result<(), ConfigError> {
        config.validate()?;
        let bytes = encrypt_config(config, HARD_CODED_SECRET)?;
        let parent = self.path.parent().ok_or(ConfigError::MissingParent)?;
        fs::create_dir_all(parent)?;

        let temporary_path = self.path.with_extension("enc.tmp");
        let mut temporary = fs::File::create(&temporary_path)?;
        temporary.write_all(&bytes)?;
        temporary.sync_all()?;
        fs::rename(&temporary_path, &self.path)?;
        Ok(())
    }
}

fn derive_key(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

fn encrypt_config(config: &AppConfig, secret: &str) -> Result<Vec<u8>, ConfigError> {
    let cipher = Aes256Gcm::new_from_slice(&derive_key(secret)).map_err(|_| ConfigError::Crypto)?;
    let mut nonce_bytes = [0_u8; NONCE_BYTES];
    OsRng.fill_bytes(&mut nonce_bytes);
    let plaintext = serde_json::to_vec(config)?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_ref())
        .map_err(|_| ConfigError::Crypto)?;

    Ok(serde_json::to_vec(&EncryptedConfig {
        version: CONFIG_VERSION,
        nonce: BASE64.encode(nonce_bytes),
        ciphertext: BASE64.encode(ciphertext),
    })?)
}

fn decrypt_config(bytes: &[u8], secret: &str) -> Result<AppConfig, ConfigError> {
    let envelope: EncryptedConfig = serde_json::from_slice(bytes)?;
    if envelope.version != CONFIG_VERSION {
        return Err(ConfigError::UnsupportedVersion(envelope.version));
    }
    let nonce = BASE64.decode(envelope.nonce)?;
    if nonce.len() != NONCE_BYTES {
        return Err(ConfigError::Crypto);
    }
    let ciphertext = BASE64.decode(envelope.ciphertext)?;
    let cipher = Aes256Gcm::new_from_slice(&derive_key(secret)).map_err(|_| ConfigError::Crypto)?;
    let plaintext = cipher
        .decrypt(Nonce::from_slice(&nonce), ciphertext.as_ref())
        .map_err(|_| ConfigError::Crypto)?;
    let config: AppConfig = serde_json::from_slice(&plaintext)?;
    config.validate()?;
    Ok(config)
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("配置无效：{0}")]
    Invalid(String),
    #[error("读取或保存配置失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("配置数据格式无效：{0}")]
    Json(#[from] serde_json::Error),
    #[error("配置编码无效：{0}")]
    Base64(#[from] base64::DecodeError),
    #[error("配置解密或完整性校验失败")]
    Crypto,
    #[error("不支持配置版本 {0}")]
    UnsupportedVersion(u8),
    #[error("配置文件路径无效")]
    MissingParent,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn valid_config() -> AppConfig {
        AppConfig {
            host: "203.0.113.10".to_owned(),
            password: "correct horse battery staple".to_owned(),
            mappings: vec![PortMapping::default()],
            ..AppConfig::default()
        }
    }

    #[test]
    fn defaults_are_real_values() {
        let config = AppConfig::default();
        assert_eq!(config.ssh_port, 22);
        assert_eq!(config.username, "root");
        assert_eq!(config.mappings[0].local_port, 5173);
        assert_eq!(config.mappings[0].remote_port, 5173);
    }

    #[test]
    fn encryption_round_trips_and_uses_random_nonce() {
        let config = valid_config();
        let first = encrypt_config(&config, HARD_CODED_SECRET).unwrap();
        let second = encrypt_config(&config, HARD_CODED_SECRET).unwrap();
        assert_ne!(first, second);
        assert_eq!(decrypt_config(&first, HARD_CODED_SECRET).unwrap(), config);
    }

    #[test]
    fn tampering_and_wrong_secret_are_rejected() {
        let config = valid_config();
        let encrypted = encrypt_config(&config, HARD_CODED_SECRET).unwrap();
        let mut envelope: EncryptedConfig = serde_json::from_slice(&encrypted).unwrap();
        envelope.ciphertext.replace_range(0..1, "A");
        let tampered = serde_json::to_vec(&envelope).unwrap();
        assert!(decrypt_config(&tampered, HARD_CODED_SECRET).is_err());
        assert!(decrypt_config(&encrypted, "wrong secret").is_err());
    }

    #[test]
    fn validation_rejects_duplicate_local_ports() {
        let mut config = valid_config();
        config.mappings.push(PortMapping {
            id: "second".to_owned(),
            local_port: 5173,
            remote_port: 8080,
        });
        assert_eq!(
            config.validate().unwrap_err().to_string(),
            "配置无效：本地端口 5173 重复"
        );
    }

    #[test]
    fn validation_rejects_zero_ports() {
        let mut config = valid_config();
        config.ssh_port = 0;
        assert!(config.validate().is_err());
        config.ssh_port = 22;
        config.mappings[0].remote_port = 0;
        assert!(config.validate().is_err());
    }

    #[test]
    fn store_round_trips_atomically() {
        let directory = tempdir().unwrap();
        let store = ConfigStore::new(directory.path().join("nested/config.enc"));
        let config = valid_config();
        assert!(!store.exists());
        store.save(&config).unwrap();
        assert!(store.exists());
        assert_eq!(store.load().unwrap(), config);
        assert!(!directory.path().join("nested/config.enc.tmp").exists());
    }
}
