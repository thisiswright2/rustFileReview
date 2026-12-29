use crate::error::{FrError, FrResult};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiConfig {
    pub provider: String,
    pub ollama: OllamaConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OllamaConfig {
    pub url: String,
    pub model: String,
    pub timeout_secs: u64,
    pub max_input_chars: usize,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: "ollama".into(),
            ollama: OllamaConfig {
                url: "http://localhost:11434".into(),
                model: "llama3.2:3b".into(),
                timeout_secs: 60,
                max_input_chars: 6000,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FullConfig {
    ai: AiConfig,
}

fn config_path() -> FrResult<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| FrError::Invalid("no data dir".into()))?;
    Ok(base.join("filereview/config.toml"))
}

pub fn load_or_create() -> FrResult<AiConfig> {
    let p = config_path()?;
    if !p.exists() {
        let def = AiConfig::default();
        save(&def)?;
        return Ok(def);
    }
    let s = std::fs::read_to_string(&p)?;
    let full: FullConfig = toml::from_str(&s)
        .map_err(|e| FrError::Invalid(format!("config parse: {e}")))?;
    Ok(full.ai)
}

pub fn save(cfg: &AiConfig) -> FrResult<()> {
    let p = config_path()?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let out = toml::to_string_pretty(&FullConfig { ai: cfg.clone() })
        .map_err(|e| FrError::Invalid(format!("config serialize: {e}")))?;
    std::fs::write(&p, out)?;
    Ok(())
}

pub trait DescriptionProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn model(&self) -> &str;
    fn generate(&self, ctx: &DescriptionContext) -> FrResult<String>;
}

pub struct DescriptionContext {
    pub path: PathBuf,
    pub name: String,
    pub mime: Option<String>,
    pub size_bytes: i64,
    pub modified_iso: String,
    pub metadata_json: Option<String>,
    pub snippet: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_ollama() {
        let d = AiConfig::default();
        assert_eq!(d.provider, "ollama");
        assert_eq!(d.ollama.model, "llama3.2:3b");
    }

    #[test]
    fn roundtrip_toml() {
        let d = AiConfig::default();
        let s = toml::to_string(&FullConfig { ai: d.clone() }).unwrap();
        let back: FullConfig = toml::from_str(&s).unwrap();
        assert_eq!(back.ai, d);
    }
}
