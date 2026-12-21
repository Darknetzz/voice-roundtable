//! Anthropic's Messages API, for a server with `api = "messages"`: what `api.rs` asks in chat
//! completions' form put in this one, and its answers read. No tool of Anthropic's own is asked for.

use super::{Call, Turn};
use crate::turns::Usage;
use anyhow::{Result, bail};
use serde_json::{Value, json};

/// The API version the requests are written for.
pub const VERSION: &str = "2026-10-21";
/// The most a reply may take, thinking and all: longer ones run into connection limits.
const MOST: u64 = 32_000;
/// The same for a model its server says nothing about.
const UNKNOWN: u64 = 16_000;

/// What a server says of one model. A field it does not take is an error, so nothing is sent on a guess.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The most it writes in one answer.
    most: Option<u64>,
    /// Whether it decides itself how much to think, and may be asked for a summary of it.
    adaptive: bool,
    /// The levels of `output_config.effort` it takes.
    efforts: Vec<String>,
}

/// The facts in a `models/<id>` answer.
pub fn facts(model: &Value) -> Facts {
    let can = &model["capabilities"];
    let yes = |able: &Value| able["supported"].as_bool().unwrap_or(false);
    let efforts = ["low", "medium", "high", "xhigh", "max"];
    Facts {
        most: model["max_tokens"].as_u64().filter(|most| *most > 0),
        adaptive: yes(&can["thinking"]["types"]["adaptive"]),
        efforts: efforts.into_iter().filter(|level| yes(&can["effort"][level])).map(String::from).collect(),
    }
}

/// The conversation as this API takes it. The system message stays first, for `body` to take out.
pub fn history(messages: Vec<Value>) -> Vec<Value> {
    let part = |part: &Value| {
        let url = part["image_url"]["url"].as_str().and_then(|url| url.strip_prefix("data:")?.split_once(";base64,"));
        match url {
            Some((mime, data)) => {
                json!({ "type": "image", "source": { "type": "base64", "media_type": mime, "data": data } })
            }
            None => part.clone(),
        }
    };
    let turned = |mut message: Value| {
        if let Some(parts) = message["content"].as_array() {
            message["content"] = parts.iter().map(part).collect();
        }
        message
    };
    messages.into_iter().map(turned).collect()
}

/// The body of one request.
pub fn body(model: &str, thinking: &str, facts: &Facts, history: &[Value], tools: &[Value]) -> Value {
    let (system, messages) = super::apart(history);
    let most = facts.most.map_or(UNKNOWN, |most| most.min(MOST));
    let mut body = json!({ "model": model, "max_tokens": most, "messages": messages });
    if !system.is_empty() {
        body["system"] = system.into();
    }
    if facts.adaptive {
        // Without `display` most models think and show nothing of it.
        body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
    }
    if facts.efforts.iter().any(|level| level == thinking) {
        body["output_config"] = json!({ "effort": thinking });
    }
    if !tools.is_empty() {
        let tool = |tool: &Value| {
            let function = &tool["function"];
            json!({
                "name": function["name"],
                "description": function["description"],
                "input_schema": function["parameters"],
            })
        };
        body["tools"] = tools.iter().map(tool).collect();
    }
    body
}

/// What an answer holds.
pub fn read(answer: &Value) -> Result<Turn> {
    let Some(blocks) = answer["content"].as_array() else { bail!("the server's answer had no message in it") };
    let stop = answer["stop_reason"].as_str().unwrap_or("");
    if stop == "refusal" {
        bail!("the model refused to answer");
    }
    let cut = matches!(stop, "max_tokens" | "model_context_window_exceeded");
    let texts = |kind: &str| -> Vec<&str> {
        blocks.iter().filter(|block| block["type"] == kind).filter_map(|block| block[kind].as_str()).collect()
    };
    let call = |block: &Value| -> Call {
        let input = Some(block["input"].clone()).filter(Value::is_object).unwrap_or_else(|| json!({}));
        let word = |key: &str| block[key].as_str().unwrap_or("").to_string();
        (word("id"), word("name"), Ok(input))
    };
    // A use of a tool cut short is not one to run.
    let calls = blocks.iter().filter(|block| !cut && block["type"] == "tool_use").map(call).collect();
    let thoughts: Vec<&str> = texts("thinking").iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect();
    Ok(Turn {
        text: texts("text").concat(),
        thought: thoughts.join("\n\n"),
        calls,
        usage: usage(&answer["usage"]),
        cut,
        // Whole, since the thinking in it is signed and checked when it comes back.
        back: vec![json!({ "role": "assistant", "content": blocks })],
    })
}

/// The tokens of an answer. What went to the cache or came from it is counted apart from the input.
fn usage(usage: &Value) -> Option<Usage> {
    let count = |key: &str| usage[key].as_u64().unwrap_or(0);
    let cached = count("cache_read_input_tokens");
    Some(Usage {
        input: usage["input_tokens"].as_u64()? + count("cache_creation_input_tokens") + cached,
        cached,
        output: count("output_tokens"),
    })
}

/// What a round's tools gave, as the calls' ids, the results and whether each failed: all in one
/// message, which is how several calls at once are answered.
pub fn results(results: Vec<(String, String, bool)>) -> Vec<Value> {
    let block = |(id, result, failed): (String, String, bool)| {
        let mut block = json!({ "type": "tool_result", "tool_use_id": id, "content": result });
        if failed {
            block["is_error"] = true.into();
        }
        block
    };
    vec![json!({ "role": "user", "content": results.into_iter().map(block).collect::<Vec<_>>() })]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn able() -> Facts {
        facts(&json!({ "max_tokens": 128_000, "capabilities": {
            "thinking": { "types": { "adaptive": { "supported": true } } },
            "effort": { "supported": true, "low": { "supported": true }, "max": { "supported": true }, "xhigh": null },
        } }))
    }

    #[test]
    fn a_request_is_put_in_anthropic_s_form() {
        let asked = history(vec![
            json!({ "role": "system", "content": "rules" }),
            json!({ "role": "assistant", "content": "Hi." }),
            json!({ "role": "user", "content": [
                { "type": "text", "text": "Attached image a.png:" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,QUJD" } },
            ] }),
        ]);
        let tool = super::super::function("chess__move", "Moves.", json!({ "type": "object" }));
        let body = body("m", "low", &able(), &asked, &[tool]);
        assert_eq!((body["system"].as_str(), body["max_tokens"].as_u64()), (Some("rules"), Some(32_000)));
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][0], json!({ "role": "assistant", "content": "Hi." }));
        assert_eq!(
            body["messages"][1]["content"][1],
            json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "QUJD" } })
        );
        let tool = json!({ "name": "chess__move", "description": "Moves.", "input_schema": { "type": "object" } });
        assert_eq!(body["tools"], json!([tool]));
        assert_eq!(body["thinking"], json!({ "type": "adaptive", "display": "summarized" }));
        assert_eq!(body["output_config"], json!({ "effort": "low" }));
    }

    #[test]
    fn a_model_is_sent_only_what_it_is_said_to_take() {
        let asked = [json!({ "role": "user", "content": "hi" })];
        let plain = body("m", "high", &Facts::default(), &asked, &[]);
        assert_eq!(plain, json!({ "model": "m", "max_tokens": 16_000, "messages": asked }));
        assert!(body("m", "xhigh", &able(), &asked, &[]).get("output_config").is_none());
        assert!(body("m", "", &able(), &asked, &[]).get("output_config").is_none());
        assert_eq!(facts(&json!({ "max_tokens": null, "capabilities": null })), Facts::default());
    }

    #[test]
    fn an_answer_is_read_and_goes_back_whole() {
        let answer = json!({
            "content": [
                { "type": "thinking", "thinking": " Look first. ", "signature": "s" },
                { "type": "text", "text": "One moment." },
                { "type": "tool_use", "id": "t1", "name": "a__b", "input": { "x": 1 } },
                { "type": "tool_use", "id": "t2", "name": "a__c", "input": {} },
            ],
            "stop_reason": "tool_use",
            "usage": { "input_tokens": 5, "cache_creation_input_tokens": 20, "cache_read_input_tokens": 100, "output_tokens": 7 },
        });
        let turn = read(&answer).unwrap();
        assert_eq!((turn.text.as_str(), turn.thought.as_str()), ("One moment.", "Look first."));
        assert_eq!(turn.calls[0], ("t1".into(), "a__b".into(), Ok(json!({ "x": 1 }))));
        assert_eq!(turn.calls.len(), 2);
        assert_eq!(turn.usage, Some(Usage { input: 125, cached: 100, output: 7 }));
        assert_eq!(turn.back, [json!({ "role": "assistant", "content": answer["content"] })]);
        let given = results(vec![("t1".into(), "ok".into(), false), ("t2".into(), "Error: no".into(), true)]);
        assert_eq!(
            given,
            [json!({ "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "t1", "content": "ok" },
                { "type": "tool_result", "tool_use_id": "t2", "content": "Error: no", "is_error": true },
            ] })]
        );
    }

    #[test]
    fn a_refusal_and_an_answer_cut_short_say_so() {
        let refused = json!({ "content": [{ "type": "text", "text": "I" }], "stop_reason": "refusal" });
        assert_eq!(read(&refused).err().unwrap().to_string(), "the model refused to answer");
        let cut = json!({
            "content": [{ "type": "tool_use", "id": "t", "name": "a__b", "input": {} }],
            "stop_reason": "max_tokens",
        });
        let turn = read(&cut).unwrap();
        assert!(turn.calls.is_empty() && turn.said().unwrap_err().to_string().contains("ran out of room"));
        let short = json!({ "content": [{ "type": "text", "text": "Half a" }], "stop_reason": "max_tokens" });
        assert_eq!(read(&short).unwrap().said().unwrap(), "Half a");
        assert!(read(&json!({})).is_err());
    }
}
