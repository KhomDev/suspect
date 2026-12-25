use serde_json::{Value, json};

use crate::map::Map;

const RULES: [(&str, &str); 5] = [
    (
        "suspect.map/unbound-account",
        "an account with no binding to anything in this instruction",
    ),
    (
        "suspect.map/no-signer",
        "an instruction that moves value, or calls another program, where no account is declared or checked as a signer",
    ),
    (
        "suspect.map/disagreement",
        "a relation that one instruction enforces and another writer of the same state type does not",
    ),
    (
        "suspect.map/body-not-resolved",
        "an instruction whose handler body was not resolved, so its checks were not read",
    ),
    (
        "suspect.map/blind-spot",
        "a stated limit of what the map examined",
    ),
];

fn location(file: &str, start: u32, end: u32) -> Value {
    json!({
        "physicalLocation": {
            "artifactLocation": { "uri": file.replace('\\', "/") },
            "region": { "startLine": start.max(1), "endLine": end.max(start).max(1) }
        }
    })
}

fn result(rule: &str, message: String, locations: Vec<Value>) -> Value {
    json!({
        "ruleId": rule,
        "level": "note",
        "message": { "text": message },
        "locations": locations,
    })
}

pub fn map_sarif(map: &Map) -> anyhow::Result<String> {
    let rules: Vec<Value> = RULES
        .iter()
        .map(|(id, text)| {
            json!({
                "id": id,
                "shortDescription": { "text": text },
                "defaultConfiguration": { "level": "note" },
            })
        })
        .collect();

    let mut results = Vec::new();
    for ins in &map.instructions {
        if !ins.body_resolved {
            results.push(result(
                "suspect.map/body-not-resolved",
                format!(
                    "instruction {}: body not resolved: this instruction's accounts are listed, its checks are not",
                    ins.name
                ),
                vec![location(&ins.span.file, ins.span.start, ins.span.end)],
            ));
        }
        for a in &ins.accounts {
            if a.unbound {
                results.push(result(
                    "suspect.map/unbound-account",
                    format!(
                        "instruction {}: account {} ({}) has no binding to anything",
                        ins.name, a.name, a.kind
                    ),
                    vec![location(&a.span.file, a.span.start, a.span.end)],
                ));
            }
        }
        if let Some(n) = &ins.no_signer {
            results.push(result(
                "suspect.map/no-signer",
                format!("instruction {}: no signer: {}", ins.name, n.note),
                vec![location(&n.span.file, n.span.start, n.span.end)],
            ));
        }
    }
    for d in &map.disagreements {
        let locations = map
            .instructions
            .iter()
            .filter(|i| d.enforced_in.contains(&i.name) || d.missing_in.contains(&i.name))
            .map(|i| location(&i.span.file, i.span.start, i.span.end))
            .collect();
        results.push(result(
            "suspect.map/disagreement",
            format!(
                "{}: {}; enforced in: {}; missing in: {}. {}",
                d.state_type,
                d.relation,
                d.enforced_in.join(", "),
                d.missing_in.join(", "),
                d.note
            ),
            locations,
        ));
    }
    for spot in &map.blind_spots {
        results.push(result(
            "suspect.map/blind-spot",
            format!("blind spot: {spot}"),
            Vec::new(),
        ));
    }

    let doc = json!({
        "$schema": "https://docs.oasis-open.org/sarif/sarif/v2.1.0/os/schemas/sarif-schema-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": {
                "name": map.tool.name,
                "version": map.tool.version,
                "informationUri": "https://github.com/KhomDev/suspect",
                "rules": rules
            }},
            "invocations": [{
                "executionSuccessful": true,
                "properties": {
                    "schema": map.schema,
                    "framework": map.framework,
                    "summary": map.summary,
                }
            }],
            "results": results
        }]
    });
    let mut s = serde_json::to_string_pretty(&doc)?;
    s.push('\n');
    Ok(s)
}
