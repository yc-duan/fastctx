//! The direct tools and the script helpers accept identical article operations.
use serde_json::{Value, json};

pub(super) fn extend(tools: &mut Vec<Value>, dream: bool) {
    let row = json!({"type":"integer","minimum":1});
    let word = json!({"type":"string","minLength":1});
    let mut properties =
        tools.iter().find(|tool| tool["name"] == "revise").expect("article schema")["inputSchema"]["properties"]
            .clone();
    properties["version"] = json!({"type":"string","description":"Original article version returned by read or rg. An intervening edit aborts the batch."});
    properties.as_object_mut().expect("fields").remove("patch");
    if dream {
        properties.as_object_mut().expect("fields").remove("category");
    }
    let mut write = json!({"type":"object","additionalProperties":false,"required":["text"],"properties":properties});
    if dream {
        write["required"] = json!(["topic", "text"]);
    }
    properties.as_object_mut().expect("fields").remove("text");
    properties["edits"] = json!({"type":"array","minItems":1,
    "description":"All ranges address the original article. An empty replacement deletes the range.",
    "items":{"oneOf":[
        {"type":"object","properties":{"start":row,"end":row,"text":{"type":"string"}},"required":["start","end","text"],"additionalProperties":false},
        {"type":"object","properties":{"before":word,"after":{"type":"string"}},"required":["before","after"],"additionalProperties":false}
    ]}});
    let edit = json!({"type":"object","additionalProperties":false,"required":["topic"],"properties":properties});
    let mut operation = json!({"type":"object","additionalProperties":false,"minProperties":1,"maxProperties":1,
        "properties":{"write":write,"edit":edit,"remove":word}});
    // Keep repeated schema fragments in only one tool description. Direct
    // writes and edits take a nonempty array with the same item shape.
    for (name, description) in [
        (
            "write",
            if dream {
                "Replace complete articles by topic. Every entry must already exist."
            } else {
                "Write one or many articles. Supply title, description and Markdown text for a new article. Include topic to replace one. Use absorb to merge other topics."
            },
        ),
        (
            "edit",
            "Edit one or many articles. Give topic, optional version and edits. Use inclusive original line numbers or a unique before/after match. Heading-only edits are allowed.",
        ),
    ] {
        let fields = operation["properties"][name].clone();
        tools.push(json!({"name":name,"description":description,
          "inputSchema":{"type":"object","required":["articles"],"properties":{"articles":{"type":"array","minItems":1,"items":fields}},"additionalProperties":false}}));
    }
    for key in ["write", "edit"] {
        operation["properties"][key] = json!({"type":"object"});
    }
    tools.push(json!({"name":"batch","description":"Commit mixed changes to this archive together. Each operation has exactly one key: write or edit with one article's fields, or remove with a topic id. All succeed or none are saved.",
      "inputSchema":{"type":"object","required":["operations"],"additionalProperties":false,"properties":{"operations":{"type":"array","items":operation,"minItems":1}}}}));
    tools.push(json!({"name":"rg","description":"Search archive headings (line 0) and article lines. Use a regex or literal:true. Continue with the fields in next.",
      "inputSchema":{"type":"object","additionalProperties":false,"required":["pattern"],"properties":{
        "pattern":word,"literal":{"type":"boolean"},"ignore_case":{"type":"boolean"},"topics":{"type":"array","items":word},
        "start":{"type":"integer","minimum":0},"line":{"type":"integer","minimum":0}
      }}}));
    tools.push(json!({"name":"pending","description":"List unanswered owner messages and their reply IDs.",
        "inputSchema":{"type":"object","properties":{},"additionalProperties":false}}));
    tools.retain(|t| fastctx_types::memories::archive_tools(dream).contains(&t["name"].as_str().unwrap_or("")));
    for tool in tools {
        if tool["name"] == "run" {
            if dream {
                tool["description"] =
                    json!("Run JavaScript on existing archive articles. No file system or conversation access.");
            }
            let extra = " Use read({topic:'p1'}), article('p1'), archives(), selectArchive(key), rg(/pattern/i), write(fieldsOrArray), edit(fieldsOrArray), remove(topic), batch([{write:fields},{edit:fields},{remove:'p2'}]). Each batch commits atomically. print(value) or return a value.";
            let description = tool["description"].as_str().unwrap_or("").to_owned();
            tool["description"] =
                json!(format!("{description}{extra}{}", if dream { "" } else { " pending() lists reply IDs." }));
        } else if dream && tool["name"] == "read" {
            tool["description"] = json!(
                "List the selected archive, or pass archives:true for the complete scope list. Use topic for numbered lines or topics for complete articles. Follow next_start, next_line and next_offset."
            );
            tool["inputSchema"]["properties"].as_object_mut().expect("read fields").remove("suggestions");
        }
    }
}
