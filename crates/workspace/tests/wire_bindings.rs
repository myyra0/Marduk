//! Keeps the checked-in client TypeScript types in lockstep with the schema.
//!
//! `app/src/transport/fixtures/wire.schema.json` is the input; this test emits
//! `app/src/transport/wire.types.ts` from it. `UPDATE_WIRE_BINDINGS=1` rewrites
//! the file, otherwise any difference fails the test.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

/// Rust schema names that keep the client's existing TypeScript name.
const RENAMES: &[(&str, &str)] = &[
    ("ConfigBindReviewDto", "ConfigBindReview"),
    ("ConfigProjectCountsDto", "ConfigProjectCounts"),
    ("ConfigProjectReviewDto", "ConfigProjectReview"),
    ("ExternalLaunchReviewDto", "ExternalLaunchReview"),
    ("FileOriginDto", "FileOrigin"),
    ("GameConfigStatusDto", "GameConfigStatus"),
    ("GameStartedDto", "GameStarted"),
    ("InstallerCardinalityDto", "InstallerCardinality"),
    ("InstallerChildOutcomeView", "InstallerChildOutcome"),
    ("InstallerFormatDto", "InstallerFormat"),
    ("InstallerGroupView", "InstallerGroup"),
    ("InstallerOptionStateDto", "InstallerOptionState"),
    ("InstallerOptionView", "InstallerOption"),
    ("InstallerPreviewUnavailable", "InstallerPreviewReason"),
    ("InstallerStepView", "InstallerStep"),
    ("InstallerTarget", "ImportTarget"),
    ("InstallerViolationView", "InstallerViolation"),
    ("LimitKindDto", "LimitKind"),
    ("PreviewContent", "FilePreviewContent"),
    ("PreviewUnavailable", "FilePreviewReason"),
    ("ReasonDto", "Reason"),
    ("ReconfigureDestinationDto", "ReconfigureDestination"),
    ("Role", "FileTargetRole"),
    ("SaveAvailabilityDto", "SaveAvailability"),
    ("SaveEntryDto", "SaveEntry"),
    ("SaveLocationDto", "SaveLocation"),
    ("SaveLocationKindDto", "SaveLocationKind"),
    ("SelectionDto", "Selection"),
];

fn schema_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/transport/fixtures/wire.schema.json")
}

fn types_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/transport/wire.types.ts")
}

fn ts_name(rust: &str) -> &str {
    RENAMES
        .iter()
        .find(|(rust_name, _)| *rust_name == rust)
        .map(|(_, ts_name)| *ts_name)
        .unwrap_or(rust)
}

/// One deterministic `export type` per `$defs` entry, sorted by emitted name.
fn emit(schema: &Value) -> String {
    let defs = schema["$defs"].as_object().expect("$defs object");
    let mut types: BTreeMap<&str, String> = BTreeMap::new();
    for (rust_name, definition) in defs {
        let emitted = emit_type(definition, 0);
        assert!(
            types.insert(ts_name(rust_name), emitted).is_none(),
            "{rust_name} collides on an emitted TypeScript name"
        );
    }

    let mut out = String::from(
        "// Generated from fixtures/wire.schema.json; do not edit by hand.\n\
         // Regenerate with `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`.\n\n",
    );
    for (name, body) in types {
        out.push_str(&format!("export type {name} = {body};\n"));
    }
    out
}

fn emit_type(schema: &Value, indent: usize) -> String {
    let object = schema.as_object().expect("schema object");

    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
        let name = reference
            .rsplit('/')
            .next()
            .expect("$ref names a definition");
        return ts_name(name).to_owned();
    }
    if let Some(value) = object.get("const") {
        return literal(value);
    }
    if let Some(values) = object.get("enum").and_then(Value::as_array) {
        return values.iter().map(literal).collect::<Vec<_>>().join(" | ");
    }
    for keyword in ["anyOf", "oneOf"] {
        if let Some(variants) = object.get(keyword).and_then(Value::as_array) {
            return variants
                .iter()
                .map(|variant| {
                    let emitted = emit_type(variant, indent);
                    if is_union(variant) {
                        format!("({emitted})")
                    } else {
                        emitted
                    }
                })
                .collect::<Vec<_>>()
                .join(" | ");
        }
    }
    if let Some(types) = object.get("type").and_then(Value::as_array) {
        let mut parts = Vec::new();
        for kind in types {
            let kind = kind.as_str().expect("type token is a string");
            parts.push(emit_kind(kind, object, indent));
        }
        return parts.join(" | ");
    }
    if let Some(kind) = object.get("type").and_then(Value::as_str) {
        return emit_kind(kind, object, indent);
    }
    "unknown".to_owned()
}

fn emit_kind(kind: &str, schema: &Map<String, Value>, indent: usize) -> String {
    match kind {
        "string" => "string".to_owned(),
        "number" | "integer" => "number".to_owned(),
        "boolean" => "boolean".to_owned(),
        "null" => "null".to_owned(),
        "array" => {
            let items = schema.get("items").expect("array has items");
            let emitted = emit_type(items, indent);
            if is_union(items) {
                format!("({emitted})[]")
            } else {
                format!("{emitted}[]")
            }
        }
        "object" => emit_object(schema, indent),
        other => panic!("unsupported schema type {other}"),
    }
}

fn emit_object(schema: &Map<String, Value>, indent: usize) -> String {
    let Some(properties) = schema
        .get("properties")
        .and_then(Value::as_object)
        .filter(|properties| !properties.is_empty())
    else {
        if let Some(Value::Object(additional)) = schema.get("additionalProperties") {
            return format!(
                "Record<string, {}>",
                emit_type(&Value::Object(additional.clone()), indent)
            );
        }
        return if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
            "Record<string, never>".to_owned()
        } else {
            "Record<string, unknown>".to_owned()
        };
    };

    let required: BTreeSet<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();

    let pad = " ".repeat(indent + 2);
    let close_pad = " ".repeat(indent);
    let mut fields: Vec<String> = Vec::new();
    for (name, property) in properties {
        let suffix = if required.contains(name.as_str()) {
            ""
        } else {
            "?"
        };
        let field = quote_property(name);
        fields.push(format!(
            "{pad}{field}{suffix}: {};",
            emit_type(property, indent + 2)
        ));
    }
    format!("{{\n{}\n{close_pad}}}", fields.join("\n"))
}

fn quote_property(name: &str) -> String {
    let mut chars = name.chars();
    let valid = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|rest| rest.is_ascii_alphanumeric() || rest == '_' || rest == '$');
    if valid {
        name.to_owned()
    } else {
        serde_json::to_string(name).expect("property name serializes")
    }
}

fn literal(value: &Value) -> String {
    serde_json::to_string(value).expect("literal serializes")
}

fn is_union(schema: &Value) -> bool {
    let Some(object) = schema.as_object() else {
        return false;
    };
    if object.contains_key("anyOf") || object.contains_key("oneOf") {
        return true;
    }
    object
        .get("type")
        .and_then(Value::as_array)
        .is_some_and(|types| types.len() > 1)
}

#[test]
fn wire_bindings_match_schema() {
    let schema_text = fs::read_to_string(schema_path()).expect("read the wire schema");
    let schema: Value = serde_json::from_str(&schema_text).expect("parse the wire schema");
    let emitted = emit(&schema);

    let defs = schema["$defs"].as_object().expect("$defs object");
    for (rust_name, _) in RENAMES {
        assert!(
            defs.contains_key(*rust_name),
            "RENAMES names {rust_name}, which is not in $defs"
        );
    }

    let mut mapped = BTreeSet::new();
    for name in defs.keys() {
        assert!(
            mapped.insert(ts_name(name)),
            "{name} maps to a TypeScript name that another definition already uses"
        );
    }

    let mut count = 0;
    for line in emitted.lines() {
        if let Some(rest) = line.strip_prefix("export type ") {
            let _name = rest
                .split_once(' ')
                .map(|(name, _)| name)
                .expect("exported type has a name");
            count += 1;
        }
    }
    assert_eq!(count, defs.len(), "every $defs entry must emit one type");

    let path = types_path();
    if std::env::var("UPDATE_WIRE_BINDINGS").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create the bindings directory");
        }
        fs::write(&path, &emitted).expect("write the bindings");
        return;
    }

    let checked_in = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert_eq!(
        checked_in, emitted,
        "client wire types drifted; rerun with UPDATE_WIRE_BINDINGS=1"
    );
}

#[test]
fn emitter_parenthesizes_a_union_array_item() {
    let schema = json!({
        "type": "array",
        "items": { "anyOf": [{ "type": "string" }, { "type": "number" }] },
    });
    assert_eq!(emit_type(&schema, 0), "(string | number)[]");
}

#[test]
fn emitter_emits_unknown_for_a_free_form_schema() {
    assert_eq!(emit_type(&json!({}), 0), "unknown");
    assert_eq!(
        emit_type(&json!({ "type": "object" }), 0),
        "Record<string, unknown>"
    );
    assert_eq!(
        emit_type(&json!({ "type": "object", "properties": {} }), 0),
        "Record<string, unknown>"
    );
    assert_eq!(
        emit_type(
            &json!({ "type": "object", "additionalProperties": false }),
            0
        ),
        "Record<string, never>"
    );
    assert_eq!(
        emit_type(
            &json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            }),
            0
        ),
        "Record<string, never>"
    );
}

#[test]
#[should_panic(expected = "unsupported schema type")]
fn emitter_refuses_an_unknown_type() {
    let _ = emit_type(&json!({ "type": "date" }), 0);
}
