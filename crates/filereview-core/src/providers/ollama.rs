use crate::config::{DescriptionContext, DescriptionProvider, OllamaConfig};
use crate::error::{FrError, FrResult};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub struct OllamaProvider {
    cfg: OllamaConfig,
}

impl OllamaProvider {
    pub fn new(cfg: OllamaConfig) -> Self { Self { cfg } }
}

#[derive(Serialize)]
struct ChatMessage<'a> { role: &'a str, content: &'a str }

#[derive(Serialize)]
struct ChatReq<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    stream: bool,
}

#[derive(Deserialize)]
struct ChatResp { message: ChatRespMessage }

#[derive(Deserialize)]
struct ChatRespMessage { content: String }

const SYSTEM_PROMPT: &str = "You are a file cataloger. Describe what this file appears to be in one sentence. Be specific: name the document type, topic, or subject. If the content is empty or unreadable, say so plainly. Do not invent details.";

impl DescriptionProvider for OllamaProvider {
    fn name(&self) -> &'static str { "ollama" }
    fn model(&self) -> &str { &self.cfg.model }

    fn generate(&self, ctx: &DescriptionContext) -> FrResult<String> {
        let snippet_trunc = ctx.snippet.as_deref().map(|s| {
            if s.len() > self.cfg.max_input_chars { &s[..self.cfg.max_input_chars] } else { s }
        }).unwrap_or("binary — no text snippet available");

        let user = format!(
            "File metadata:\n  name: {}\n  mime: {}\n  size: {} bytes\n  modified: {}\n  path: {}\n\nFormat-specific metadata (from extractor): {}\n\nContent snippet (first {} chars):\n{}",
            ctx.name,
            ctx.mime.as_deref().unwrap_or("?"),
            ctx.size_bytes,
            ctx.modified_iso,
            ctx.path.display(),
            ctx.metadata_json.as_deref().unwrap_or("{}"),
            snippet_trunc.len(),
            snippet_trunc,
        );

        let body = ChatReq {
            model: &self.cfg.model,
            messages: vec![
                ChatMessage { role: "system", content: SYSTEM_PROMPT },
                ChatMessage { role: "user", content: &user },
            ],
            stream: false,
        };

        let url = format!("{}/api/chat", self.cfg.url.trim_end_matches('/'));
        let resp = ureq::agent()
            .request("POST", &url)
            .timeout(Duration::from_secs(self.cfg.timeout_secs))
            .send_json(&body);

        match resp {
            Ok(r) => {
                let parsed: ChatResp = r.into_json()
                    .map_err(|e| FrError::Invalid(format!("ollama response parse: {e}")))?;
                let trimmed = parsed.message.content.trim().to_string();
                if trimmed.is_empty() {
                    return Err(FrError::Invalid("ollama returned empty content".into()));
                }
                Ok(trimmed)
            }
            Err(ureq::Error::Status(_, r)) => {
                let body = r.into_string().unwrap_or_default();
                if body.contains("model") && body.contains("not found") {
                    Err(FrError::Invalid(format!(
                        "model '{}' not found — pull it: ollama pull {}",
                        self.cfg.model, self.cfg.model
                    )))
                } else {
                    Err(FrError::Invalid(format!("ollama http error: {body}")))
                }
            }
            Err(ureq::Error::Transport(t)) => {
                Err(FrError::Invalid(format!(
                    "ollama not reachable at {} — start it with: ollama serve ({})",
                    self.cfg.url, t
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reports_helpful_error_when_unreachable() {
        let p = OllamaProvider::new(OllamaConfig {
            url: "http://127.0.0.1:1".into(),  // guaranteed nothing listens
            model: "llama3.2:3b".into(),
            timeout_secs: 2,
            max_input_chars: 100,
        });
        let r = p.generate(&DescriptionContext {
            path: PathBuf::from("/tmp/x.txt"),
            name: "x.txt".into(),
            mime: Some("text/plain".into()),
            size_bytes: 10,
            modified_iso: "2026-12-28T00:00:00Z".into(),
            metadata_json: None,
            snippet: Some("hello".into()),
        });
        let err = r.unwrap_err().to_string();
        assert!(err.contains("ollama not reachable"), "got: {err}");
    }
}
