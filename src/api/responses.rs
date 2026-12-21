//! OpenAI's Responses API, which xAI has too, for a server with `api = "responses"`: what `api.rs`
//! asks in chat completions' form put in this one, and its answers read. Nothing is stored there,
//! and none of the servers' own tools is asked for.

use super::{Call, Turn};
use crate::turns::Usage;
use anyhow::{Result, bail};
use serde_json::{Value, json};

/// The conversation as this API takes it. The system message stays first, for `body` to take out.
pub fn history(messages: Vec<Value>) -> Vec<Value> {
    let part = |part: &Value| match part["image_url"]["url"].as_str() {
        Some(url) => json!({ "type": "input_image", "image_url": url }),
        None => json!({ "type": "input_text", "text": part["text"] }),
    };
    let turned = |mut message: Value| {
        if let Some(parts) = message["content"].as_array() {
            message["content"] = parts.iter().map(part).collect();
        }
        message
    };
    messages.into_iter().map(turned).collect()
}

/// The body of one request. `summary` asks for a summary of the reasoning, which some models and
/// accounts are refused.
pub fn body(model: &str, thinking: &str, summary: bool, history: &[Value], tools: &[Value]) -> Value {
    let (system, input) = super::apart(history);
    let mut body = json!({ "model": model, "input": input, "store": false });
    if !system.is_empty() {
        body["instructions"] = system.into();
    }
    if !thinking.is_empty() {
        body["reasoning"]["effort"] = thinking.into();
    }
    if summary {
        body["reasoning"]["summary"] = "auto".into();
    }
    if !tools.is_empty() {
        let tool = |tool: &Value| {
            let function = &tool["function"];
            // Left out, `strict` may be on, which the schemas of others' tools do not pass.
            json!({
                "type": "function",
                "name": function["name"],
                "description": function["description"],
                "parameters": function["parameters"],
                "strict": false,
            })
        };
        body["tools"] = tools.iter().map(tool).collect();
    }
    body
}

/// What an answer holds.
pub fn read(answer: &Value) -> Result<Turn> {
    let Some(items) = answer["output"].as_array() else { bail!("the server's answer had no message in it") };
    if answer["incomplete_details"]["reason"] == "content_filter" {
        bail!("the server's content filter stopped the answer");
    }
    let cut = answer["status"] == "incomplete";
    let of = |kind: &'static str| items.iter().filter(move |item| item["type"] == kind);
    let parts = |item: &Value, key: &str| item[key].as_array().cloned().unwrap_or_default();
    let mut text = String::new();
    for part in of("message").flat_map(|item| parts(item, "content")) {
        if let Some(refusal) = part["refusal"].as_str() {
            bail!("the model refused to answer: {}", refusal.chars().take(300).collect::<String>());
        }
        text.push_str(part["text"].as_str().unwrap_or(""));
    }
    let thoughts: Vec<String> = of("reasoning")
        .flat_map(|item| parts(item, "summary"))
        .filter_map(|part| part["text"].as_str().map(|text| text.trim().to_string()))
        .filter(|text| !text.is_empty())
        .collect();
    let call = |item: &Value| -> Call {
        let word = |key: &str| item[key].as_str().unwrap_or("").to_string();
        // The arguments come as JSON in a string; a model that sends none means none.
        let arguments = serde_json::from_str(&word("arguments")).ok().filter(Value::is_object);
        (word("call_id"), word("name"), Ok(arguments.unwrap_or_else(|| json!({}))))
    };
    Ok(Turn {
        text,
        thought: thoughts.join("\n\n"),
        // A use of a tool cut short is not one to run.
        calls: of("function_call").filter(|_| !cut).map(call).collect(),
        usage: usage(&answer["usage"]),
        cut,
        // Every item in its order: a call is refused without the reasoning that led to it.
        back: items.clone(),
    })
}

/// The tokens of an answer.
fn usage(usage: &Value) -> Option<Usage> {
    Some(Usage {
        input: usage["input_tokens"].as_u64()?,
        cached: usage["input_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0),
        output: usage["output_tokens"].as_u64().unwrap_or(0),
    })
}

/// What a round's tools gave, as the calls' ids, the results and whether each failed: an item each.
pub fn results(results: Vec<(String, String, bool)>) -> Vec<Value> {
    let item = |(id, result, _)| json!({ "type": "function_call_output", "call_id": id, "output": result });
    results.into_iter().map(item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_put_in_the_responses_form() {
        let asked = history(vec![
            json!({ "role": "system", "content": "rules" }),
            json!({ "role": "assistant", "content": "Hi." }),
            json!({ "role": "user", "content": [
                { "type": "text", "text": "Attached image a.png:" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,QUJD" } },
            ] }),
        ]);
        let tool = super::super::function("chess__move", "Moves.", json!({ "type": "object" }));
        assert_eq!(
            body("m", "xhigh", true, &asked, &[tool]),
            json!({
                "model": "m",
                "instructions": "rules",
                "input": [
                    { "role": "assistant", "content": "Hi." },
                    { "role": "user", "content": [
                        { "type": "input_text", "text": "Attached image a.png:" },
                        { "type": "input_image", "image_url": "data:image/png;base64,QUJD" },
                    ] },
                ],
                "store": false,
                "reasoning": { "effort": "xhigh", "summary": "auto" },
                "tools": [{
                    "type": "function",
                    "name": "chess__move",
                    "description": "Moves.",
                    "parameters": { "type": "object" },
                    "strict": false,
                }],
            })
        );
        assert!(body("m", "", false, &asked, &[]).get("reasoning").is_none());
    }

    #[test]
    fn an_answer_is_read_and_goes_back_whole() {
        let answer = json!({
            "status": "completed",
            "error": null,
            "output": [
                { "type": "reasoning", "id": "r", "summary": [{ "type": "summary_text", "text": " Look first. " }], "encrypted_content": "e" },
                { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "One moment." }] },
                { "type": "function_call", "id": "f", "call_id": "c1", "name": "a__b", "arguments": "{\"x\":1}" },
                { "type": "function_call", "id": "g", "call_id": "c2", "name": "a__c", "arguments": "" },
            ],
            "usage": { "input_tokens": 50, "input_tokens_details": { "cached_tokens": 40 }, "output_tokens": 9, "total_tokens": 59 },
        });
        let turn = read(&answer).unwrap();
        assert_eq!((turn.text.as_str(), turn.thought.as_str()), ("One moment.", "Look first."));
        assert_eq!(turn.calls[0], ("c1".into(), "a__b".into(), Ok(json!({ "x": 1 }))));
        assert_eq!(turn.calls[1], ("c2".into(), "a__c".into(), Ok(json!({}))));
        assert_eq!(turn.usage, Some(Usage { input: 50, cached: 40, output: 9 }));
        assert_eq!(Value::from(turn.back), answer["output"]);
        let given = results(vec![("c1".into(), "ok".into(), false)]);
        assert_eq!(given, [json!({ "type": "function_call_output", "call_id": "c1", "output": "ok" })]);
    }

    #[test]
    fn a_refusal_and_an_answer_cut_short_say_so() {
        let refused =
            json!({ "output": [{ "type": "message", "content": [{ "type": "refusal", "refusal": "No." }] }] });
        assert_eq!(read(&refused).err().unwrap().to_string(), "the model refused to answer: No.");
        let cut = json!({
            "status": "incomplete",
            "incomplete_details": { "reason": "max_output_tokens" },
            "output": [{ "type": "function_call", "call_id": "c", "name": "a__b", "arguments": "{\"x\":" }],
        });
        let turn = read(&cut).unwrap();
        assert!(turn.calls.is_empty() && turn.said().unwrap_err().to_string().contains("ran out of room"));
        let filtered =
            json!({ "status": "incomplete", "incomplete_details": { "reason": "content_filter" }, "output": [] });
        assert!(read(&filtered).is_err() && read(&json!({})).is_err());
    }
}
