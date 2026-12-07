use super::{EvaluationResult, Evaluator};
use crate::dataset::TestCase;
use crate::model::ModelResponse;
use anyhow::Result;
use async_trait::async_trait;
use jsonschema::JSONSchema;
use serde_json::Value;

#[derive(Default)]
pub struct JsonSchemaEvaluator;

impl JsonSchemaEvaluator {
    pub fn new() -> Self {
        Self
    }

    /// Extract JSON substring from raw response text (handles markdown ```json blocks)
    pub fn extract_json(text: &str) -> Option<Value> {
        let trimmed = text.trim();
        // 1. Try parsing whole text
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            return Some(v);
        }

        // 2. Try extract from ```json ... ```
        if let Some(start_idx) = trimmed.find("```json") {
            let after_start = &trimmed[start_idx + 7..];
            if let Some(end_idx) = after_start.find("```") {
                let code = after_start[..end_idx].trim();
                if let Ok(v) = serde_json::from_str::<Value>(code) {
                    return Some(v);
                }
            }
        }

        // 3. Try extract from first '{' to last '}' or '[' to ']'
        if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
            if s < e {
                if let Ok(v) = serde_json::from_str::<Value>(&trimmed[s..=e]) {
                    return Some(v);
                }
            }
        }
        if let (Some(s), Some(e)) = (trimmed.find('['), trimmed.rfind(']')) {
            if s < e {
                if let Ok(v) = serde_json::from_str::<Value>(&trimmed[s..=e]) {
                    return Some(v);
                }
            }
        }

        // 4. Scan balanced {...} blocks (string-aware) and try the last one
        // first. Judges often emit a JSON object followed by prose, or two
        // objects; the naive first-`{`..last-`}` slice fails on both.
        for candidate in balanced_object_slices(trimmed).into_iter().rev() {
            if let Ok(v) = serde_json::from_str::<Value>(candidate) {
                return Some(v);
            }
        }

        None
    }
}

#[async_trait]
impl Evaluator for JsonSchemaEvaluator {
    async fn evaluate(
        &self,
        test_case: &TestCase,
        response: &ModelResponse,
    ) -> Result<EvaluationResult> {
        let schema_val = match &test_case.schema {
            Some(s) => s,
            None => {
                return Ok(EvaluationResult::fail("No schema specified in test case"));
            }
        };

        let json_data = match Self::extract_json(&response.text) {
            Some(j) => j,
            None => {
                return Ok(EvaluationResult::fail(
                    "Failed to extract valid JSON from model response",
                ));
            }
        };

        let compiled_schema = match JSONSchema::compile(schema_val) {
            Ok(s) => s,
            Err(e) => {
                return Ok(EvaluationResult::fail(format!(
                    "Invalid JSON schema in test case: {e}"
                )));
            }
        };

        let validation_result = compiled_schema.validate(&json_data);
        if let Err(errors) = validation_result {
            let err_msgs: Vec<String> = errors.map(|e| e.to_string()).collect();
            Ok(EvaluationResult::fail(format!(
                "JSON schema validation failed: {}",
                err_msgs.join("; ")
            )))
        } else {
            Ok(EvaluationResult::pass(
                "JSON format and schema validated successfully",
            ))
        }
    }
}

/// Return every balanced top-level `{...}` slice, ignoring braces inside
/// JSON strings. Used as a last-resort parser for chatty judge output.
fn balanced_object_slices(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    let mut in_string = false;
    let mut escaped = false;
    for (i, ch) in text.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if let Some(s) = start.take() {
                        out.push(&text[s..=i]);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_json_before_trailing_prose() {
        let text = "Here is my verdict:\n{\"score\": 0.9, \"passed\": true}\nHope that helps!";
        let v = JsonSchemaEvaluator::extract_json(text).expect("should parse");
        assert_eq!(v.get("score").and_then(|s| s.as_f64()), Some(0.9));
    }

    #[test]
    fn finds_last_json_object_when_two_are_emitted() {
        let text = "Draft {\"score\": 0.1}\nFinal {\"score\": 0.8, \"passed\": true}";
        let v = JsonSchemaEvaluator::extract_json(text).expect("should parse");
        assert_eq!(v.get("score").and_then(|s| s.as_f64()), Some(0.8));
    }

    #[test]
    fn ignores_braces_inside_strings() {
        let text = "{\"reason\": \"use {braces} carefully\", \"score\": 0.7}";
        let v = JsonSchemaEvaluator::extract_json(text).expect("should parse");
        assert_eq!(v.get("score").and_then(|s| s.as_f64()), Some(0.7));
    }
}
