use crate::config::{DescriptionContext, DescriptionProvider};
use crate::error::FrResult;

pub struct ClaudeSnippetProvider;

impl DescriptionProvider for ClaudeSnippetProvider {
    fn name(&self) -> &'static str { "claude_snippet" }
    fn model(&self) -> &str { "claude" }

    fn generate(&self, _ctx: &DescriptionContext) -> FrResult<String> {
        // Signal to callers that they should use describe_file(ai) + annotate_file instead.
        Ok("__USE_DESCRIBE_FILE_AI__".into())
    }
}
