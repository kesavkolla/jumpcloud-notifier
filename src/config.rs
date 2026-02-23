use config::{Config, ConfigError, Environment, File, FileFormat};
use lazy_static::lazy_static;
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Deserialize, Clone)]
pub struct PolicyConfig {
    pub password_max_age_days: u8,
}

#[derive(Debug, Deserialize, Clone)]
pub struct WatcherConfig {
    pub check_interval_minutes: u16,
    pub warn_days: u8,
    pub notify_days: u8,
}

#[derive(Debug, Deserialize, Clone)]
pub struct Settings {
    pub policy: PolicyConfig,
    pub watcher: WatcherConfig,
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("~/.config"))
        .join("jc-password-watcher")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.toml")
}

impl Settings {
    pub fn new() -> Result<Self, ConfigError> {
        let config_path = config_path();
        if !config_path.exists() {
            let _ = fs::create_dir_all(config_dir());
        }
        let settings = Config::builder()
            .add_source(
                File::from(config_path)
                    .format(FileFormat::Toml)
                    .required(true),
            )
            .add_source(Environment::with_prefix("JCW").separator("__"))
            .build()
            .unwrap_or_else(|e| {
                tracing::error!("Config build failed: {e}, using defaults");
                Config::builder()
                    .set_default("policy.password_max_age_days", 90)
                    .unwrap()
                    .set_default("watcher.check_interval_minutes", 60)
                    .unwrap()
                    .set_default("watcher.warn_days", 10)
                    .unwrap()
                    .set_default("watcher.notify_days", 10)
                    .unwrap()
                    .build()
                    .unwrap()
            });
        settings.try_deserialize()
    }
}

lazy_static! {
    pub static ref CONFIG: Settings = Settings::new().expect("fail to load config");
}
