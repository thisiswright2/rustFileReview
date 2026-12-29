use crate::config::{AiConfig, DescriptionProvider};
use crate::error::{FrError, FrResult};

pub mod ollama;
pub mod claude_snippet;

pub fn build_provider(cfg: &AiConfig) -> FrResult<Box<dyn DescriptionProvider>> {
    match cfg.provider.as_str() {
        "ollama" => Ok(Box::new(ollama::OllamaProvider::new(cfg.ollama.clone()))),
        "claude_snippet" => Ok(Box::new(claude_snippet::ClaudeSnippetProvider)),
        other => Err(FrError::Invalid(format!("unknown ai provider: {other}"))),
    }
}
