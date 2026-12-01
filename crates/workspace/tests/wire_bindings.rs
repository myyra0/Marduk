//! Keeps the checked-in client TypeScript bindings in lockstep with the schema.
//!
//! `app/src/transport/fixtures/wire.schema.json` is the input; this test emits
//! `app/src/transport/wire.types.ts` and `app/src/transport/wire.enums.ts` from
//! it. `UPDATE_WIRE_BINDINGS=1` rewrites the files, otherwise any difference
//! fails the test.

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
    ("LaunchCleanup", "LaunchCleanup"),
    ("LaunchDiscard", "LaunchDiscard"),
    ("LaunchExecutable", "LaunchExecutable"),
    ("LaunchIntent", "LaunchIntent"),
    ("LaunchProcess", "LaunchProcess"),
    ("LaunchRecord", "LaunchRecord"),
    ("LaunchSetting", "LaunchSetting"),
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

fn enums_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/transport/wire.enums.ts")
}

fn parsers_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/transport/wire.parsers.ts")
}

/// `$defs` whose parser is hand-written in `wire.special.ts`; the generated
/// module re-exports them so it still offers one parser per definition.
const SPECIAL_DEFS: &[&str] = &[
    "Availability",
    "Detail",
    "Reconciliation",
    "SelectionDto",
    "WireError",
];

const PARSER_KEY: &str = "x-marduk-parser";
const ITEM_PARSER_KEY: &str = "x-marduk-item-parser";
const REQUIRED_KEY: &str = "x-marduk-required";
const ALWAYS_KEY: &str = "x-marduk-always";
const DEFAULT_KEY: &str = "x-marduk-default";
const STRICT_KEY: &str = "x-marduk-strict";
const CLOSED_KEY: &str = "x-marduk-closed";
const FIELD_KEY: &str = "x-marduk-field";

/// Closed token sets that live in `wire.special.ts` rather than the generated
/// enum module; an annotation names the array, not its home.
const CLIENT_ARRAYS: &[&str] = &[
    "CLEANUP_STATES",
    "DEPLOY_SETTINGS",
    "LAUNCH_STATES",
    "MANAGED_MODES",
    "NATIVE_ENCODINGS",
    "NO_ACTIVE_DEPLOYMENT_CODES",
    "PHASES",
    "PHYSICAL_MODES",
    "PREPARED_MAPPINGS",
    "PREVIEW_ROLES",
    "QUARANTINE_REASONS",
    "SUPPORT_LOG_SOURCES",
];

/// Schema definitions that are pure string-token enums the client validates,
/// with the runtime array name the client exports.
const ENUM_ARRAYS: &[(&str, &str)] = &[
    ("ArchivePreviewFormat", "ARCHIVE_PREVIEW_FORMATS"),
    ("Code", "CODES"),
    ("Direction", "DIRECTIONS"),
    ("FileBlacklistKind", "FILE_BLACKLIST_KINDS"),
    ("FileBlacklistMatch", "FILE_BLACKLIST_MATCHES"),
    ("GameArchiveKind", "GAME_ARCHIVE_KINDS"),
    ("GameCatalogAvailability", "GAME_CATALOG_AVAILABILITIES"),
    ("GameDeployKind", "GAME_DEPLOY_KINDS"),
    ("GameLaunchKind", "GAME_LAUNCH_KINDS"),
    ("GamePluginKind", "GAME_PLUGIN_KINDS"),
    ("GameSaveKind", "GAME_SAVE_KINDS"),
    ("GameSettingsKind", "GAME_SETTINGS_KINDS"),
    ("GroupRowStatus", "GROUP_ROW_STATUSES"),
    ("InstallerCardinalityDto", "INSTALLER_CARDINALITIES"),
    ("InstallerFormatDto", "INSTALLER_FORMATS"),
    ("InstallerOptionStateDto", "INSTALLER_OPTION_STATES"),
    ("InstallerPreviewUnavailable", "INSTALLER_PREVIEW_REASONS"),
    ("Kind", "OPERATION_KINDS"),
    ("LimitKindDto", "LIMIT_KINDS"),
    ("ProfileKind", "PROFILE_KINDS"),
    ("ProfileMoveMethod", "PROFILE_MOVE_METHODS"),
    ("ProfileRowKind", "PROFILE_ROW_KINDS"),
    ("ReasonDto", "REASONS"),
    ("ReconfigureKind", "RECONFIGURE_KINDS"),
    ("Role", "FILE_TARGET_ROLES"),
    ("SaveAvailabilityDto", "SAVE_AVAILABILITIES"),
    ("SaveChangeKind", "SAVE_CHANGE_KINDS"),
    ("SaveCleanupReason", "SAVE_CLEANUP_REASONS"),
    ("SaveCleanupStatus", "SAVE_CLEANUP_STATUSES"),
    ("SaveLocationKindDto", "SAVE_LOCATION_KINDS"),
    ("SaveStore", "SAVE_STORES"),
    ("ScanIssueKind", "SCAN_ISSUE_KINDS"),
    ("Slot", "RETAINED_SLOTS"),
    ("SupportExportState", "SUPPORT_EXPORT_STATES"),
];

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

/// One deterministic `as const` array per mirrored enum, sorted by emitted name.
fn emit_enums(schema: &Value) -> String {
    let defs = schema["$defs"].as_object().expect("$defs object");
    let mut arrays: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (rust_name, array_name) in ENUM_ARRAYS {
        let definition = defs
            .get(*rust_name)
            .unwrap_or_else(|| panic!("{rust_name} is not in $defs"));
        let values = string_values(definition)
            .unwrap_or_else(|| panic!("{rust_name} does not serialize to string tokens"));
        assert!(
            arrays.insert(array_name, values).is_none(),
            "{array_name} is emitted twice"
        );
    }
    // `GameCatalogSource` is the only mirrored enum with no `$defs` entry: its
    // schema is inlined by `game_catalog_source_schema` because `TitleSource`
    // has no schema derive.
    let catalog_source = &defs["GameCapabilities"]["properties"]["source"];
    let values = string_values(catalog_source).expect("GameCapabilities.source is a string enum");
    assert!(
        arrays.insert("GAME_CATALOG_SOURCES", values).is_none(),
        "GAME_CATALOG_SOURCES is emitted twice"
    );

    let mut out = String::from(
        "// Generated from fixtures/wire.schema.json; do not edit by hand.\n\
         // Regenerate with `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`.\n\n",
    );
    for (name, values) in arrays {
        out.push_str(&format!("export const {name} = [\n"));
        for value in values {
            out.push_str(&format!("  {},\n", literal(&Value::String(value))));
        }
        out.push_str("] as const;\n\n");
    }
    out
}

/// Every string token a string-only schema definition can produce, in schema
/// order. `None` when the definition carries data rather than a closed token set.
fn string_values(schema: &Value) -> Option<Vec<String>> {
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        return values
            .iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect();
    }
    if let Some(value) = schema.get("const").and_then(Value::as_str) {
        return Some(vec![value.to_owned()]);
    }
    for keyword in ["oneOf", "anyOf"] {
        if let Some(variants) = schema.get(keyword).and_then(Value::as_array) {
            let mut values = Vec::new();
            for variant in variants {
                values.extend(string_values(variant)?);
            }
            return Some(values);
        }
    }
    None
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

/// A JavaScript expression naming the field path an error is reported at.
#[derive(Clone)]
enum Path {
    Root,
    Prop(Box<Path>, String),
    Item(Box<Path>, String),
}

impl Path {
    fn prop(&self, name: &str) -> Self {
        Self::Prop(Box::new(self.clone()), name.to_owned())
    }

    fn item(&self, index: &str) -> Self {
        Self::Item(Box::new(self.clone()), index.to_owned())
    }

    fn render(&self) -> String {
        match self {
            Self::Root => "field".to_owned(),
            _ => format!("`{}`", self.text()),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Root => "${field}".to_owned(),
            Self::Prop(inner, name) => format!("{}.{name}", inner.text()),
            Self::Item(inner, index) => format!("{}[${{{index}}}]", inner.text()),
        }
    }
}

/// Builds `wire.parsers.ts`. Every structural decision comes from the schema;
/// `x-marduk-*` annotations carry the refusals the schema cannot express.
struct ParserEmitter {
    types: BTreeSet<String>,
    enums: BTreeSet<String>,
    specials: BTreeSet<String>,
}

fn emit_parsers(schema: &Value) -> String {
    let defs = schema["$defs"].as_object().expect("$defs object");
    let mut emitter = ParserEmitter {
        types: BTreeSet::new(),
        enums: BTreeSet::new(),
        specials: BTreeSet::new(),
    };

    let mut bodies: BTreeMap<String, String> = BTreeMap::new();
    for (rust_name, definition) in defs {
        let name = ts_name(rust_name);
        let emitted = if SPECIAL_DEFS.contains(&rust_name.as_str()) {
            String::new()
        } else {
            emitter.emit_parser(rust_name, name, definition)
        };
        assert!(
            bodies.insert(name.to_owned(), emitted).is_none(),
            "{name} collides on an emitted parser name"
        );
    }

    let extras = emitter.emit_extras();

    let mut out = String::from(
        "// Generated from fixtures/wire.schema.json; do not edit by hand.\n\
         // Regenerate with `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`.\n\n",
    );

    if !emitter.types.is_empty() {
        out.push_str("import type {\n");
        for name in &emitter.types {
            out.push_str(&format!("  {name},\n"));
        }
        out.push_str("} from './wire.types';\n");
    }
    out.push_str("import {\n");
    for name in &emitter.specials {
        out.push_str(&format!("  {name},\n"));
    }
    out.push_str("} from './wire.special';\n");
    if !emitter.enums.is_empty() {
        out.push_str("import {\n");
        for name in &emitter.enums {
            out.push_str(&format!("  {name},\n"));
        }
        out.push_str("} from './wire.enums';\n");
    }
    out.push('\n');

    for body in bodies.values() {
        if !body.is_empty() {
            out.push_str(body);
            out.push('\n');
        }
    }
    out.push_str(&extras);

    out.push_str(
        "export {\n\
         \x20 parseAvailability,\n\
         \x20 parseDecimal,\n\
         \x20 parseDetail,\n\
         \x20 parseEnvelope,\n\
         \x20 parseFolderChoice,\n\
         \x20 parseId,\n\
         \x20 parseReconciliation,\n\
         \x20 parseRevision,\n\
         \x20 parseSelection,\n\
         \x20 parseSupportDestination,\n\
         \x20 parseWireError,\n\
         } from './wire.special';\n",
    );

    out
}

impl ParserEmitter {
    fn emit_parser(&mut self, rust_name: &str, name: &str, definition: &Value) -> String {
        self.types.insert(name.to_owned());
        let default = definition
            .get(FIELD_KEY)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| lower_camel(name));
        if string_values(definition).is_some() {
            return self.emit_enum(rust_name, name, definition, &default);
        }
        if let Some(variants) = union_variants(definition) {
            let variants = variants.clone();
            return self.emit_union(name, &variants, &default);
        }
        if definition.get("type").and_then(Value::as_str) == Some("object") {
            return self.emit_object(name, definition, &default);
        }
        panic!("{name} has no parser shape");
    }

    fn emit_enum(
        &mut self,
        rust_name: &str,
        name: &str,
        definition: &Value,
        default: &str,
    ) -> String {
        let allowed = if let Some(array) = enum_array(rust_name) {
            self.enums.insert(array.to_owned());
            array.to_owned()
        } else {
            let values = string_values(definition).expect("string values");
            let literals: Vec<String> = values
                .iter()
                .map(|value| literal(&Value::String(value.clone())))
                .collect();
            format!("[{}] as const", literals.join(", "))
        };
        format!(
            "export function parse{name}(value: unknown, field = '{default}'): {name} {{\n  return oneOf(value, {allowed}, field);\n}}\n"
        )
    }

    fn emit_object(&mut self, name: &str, definition: &Value, default: &str) -> String {
        let body = self.object_body(definition, "object");
        format!(
            "export function parse{name}(value: unknown, field = '{default}'): {name} {{\n{}\n}}\n",
            body.join("\n")
        )
    }

    fn object_body(&mut self, definition: &Value, local: &str) -> Vec<String> {
        let mut lines = Vec::new();
        lines.push(format!("  const {local} = record(value, field);"));
        self.specials.insert("record".to_owned());
        lines.extend(self.presence_checks(definition, local));
        lines.extend(self.closed_check(definition, local));

        let required: BTreeSet<&str> = definition
            .get("required")
            .and_then(Value::as_array)
            .map(|names| names.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let properties = definition
            .get("properties")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut fields = Vec::new();
        for (property, schema) in &properties {
            fields.push(self.field_entry(
                property,
                schema,
                required.contains(property.as_str()),
                local,
                0,
            ));
        }
        lines.push(format!("  return {{\n{}\n  }};", fields.join("\n")));
        lines
    }

    fn presence_checks(&mut self, definition: &Value, local: &str) -> Vec<String> {
        let Some(properties) = definition.get("properties").and_then(Value::as_object) else {
            return Vec::new();
        };
        let keys: Vec<String> = properties
            .iter()
            .filter(|(_, schema)| schema.get(REQUIRED_KEY).and_then(Value::as_bool) == Some(true))
            .map(|(property, _)| literal(&Value::String(property.clone())))
            .collect();
        if keys.is_empty() {
            return Vec::new();
        }
        self.specials.insert("WireFormatError".to_owned());
        vec![
            format!("  for (const key of [{}]) {{", keys.join(", ")),
            format!(
                "    if (!(key in {local})) {{\n      throw new WireFormatError(`${{field}}.${{key}}: missing`);\n    }}"
            ),
            "  }".to_owned(),
        ]
    }

    /// `additionalProperties: false` is ignored on purpose: the schema carries
    /// it on request DTOs and response types whose hand parsers do not refuse
    /// unknown keys, and parity with the oracle wins over schema strictness.
    /// Only an explicit `x-marduk-closed` marker refuses unknown keys.
    fn closed_check(&mut self, definition: &Value, local: &str) -> Vec<String> {
        if definition.get(CLOSED_KEY).and_then(Value::as_bool) != Some(true) {
            return Vec::new();
        }
        let properties = definition
            .get("properties")
            .and_then(Value::as_object)
            .expect("closed definition has properties");
        let keys: Vec<String> = properties
            .keys()
            .map(|key| literal(&Value::String(key.clone())))
            .collect();
        self.specials.insert("WireFormatError".to_owned());
        vec![
            format!("  for (const key of [{}]) {{", keys.join(", ")),
            format!(
                "    if (!(key in {local})) {{\n      throw new WireFormatError(`${{field}}.${{key}}: missing`);\n    }}"
            ),
            "  }".to_owned(),
            format!(
                "  if (Object.keys({local}).length !== {}) {{\n    throw new WireFormatError(`${{field}}: unexpected keys`);\n  }}",
                properties.len()
            ),
        ]
    }

    fn field_entry(
        &mut self,
        name: &str,
        schema: &Value,
        required: bool,
        local: &str,
        depth: usize,
    ) -> String {
        let path = Path::Root.prop(name);
        let value = format!("{local}.{name}");
        let annotation = schema.get(PARSER_KEY).and_then(Value::as_str);
        if annotation == Some("optionalList") {
            let mut bare = schema.clone();
            bare.as_object_mut()
                .expect("property object")
                .remove(PARSER_KEY);
            let expr = self.value_expr(&bare, &value, &path, depth);
            return format!("    {name}: {value} == null ? [] : {expr},");
        }
        let expr = self.value_expr(schema, &value, &path, depth);
        let present = required
            || schema.get(REQUIRED_KEY).and_then(Value::as_bool) == Some(true)
            || schema.get(ALWAYS_KEY).and_then(Value::as_bool) == Some(true);
        if let Some(default) = schema.get(DEFAULT_KEY) {
            return format!(
                "    {name}: {value} === undefined ? {} : {expr},",
                literal(default)
            );
        }
        if present {
            if is_nullable(schema) {
                format!("    {name}: {value} == null ? null : {expr},")
            } else {
                format!("    {name}: {expr},")
            }
        } else if schema.get(STRICT_KEY).and_then(Value::as_bool) == Some(true) {
            format!("    ...({value} === undefined ? {{}} : {{ {name}: {expr} }}),")
        } else {
            format!("    ...({value} == null ? {{}} : {{ {name}: {expr} }}),")
        }
    }

    fn value_expr(&mut self, schema: &Value, value: &str, path: &Path, depth: usize) -> String {
        let rendered = path.render();
        if let Some(annotation) = schema.get(PARSER_KEY).and_then(Value::as_str) {
            if schema.get("type").and_then(Value::as_str) == Some("array") {
                let index = if depth == 0 {
                    "index".to_owned()
                } else {
                    format!("index{depth}")
                };
                let mut item = schema.get("items").expect("array items").clone();
                item.as_object_mut()
                    .expect("array item schema")
                    .insert(PARSER_KEY.to_owned(), Value::String(annotation.to_owned()));
                let item_expr = self.value_expr(&item, "entry", &path.item(&index), depth + 1);
                self.specials.insert("list".to_owned());
                return format!("list({value}, {rendered}).map((entry, {index}) => {item_expr})");
            }
            if let Some(array) = annotation.strip_prefix("oneOf:") {
                if CLIENT_ARRAYS.contains(&array) {
                    self.specials.insert(array.to_owned());
                } else {
                    self.enums.insert(array.to_owned());
                }
                return format!("oneOf({value}, {array}, {rendered})");
            }
            if annotation == "parseDecimal" {
                // No hand parser passes `allowZero = true`; the annotation has
                // no spelling for it and this is the only supported mode.
                self.specials.insert(annotation.to_owned());
                return format!("parseDecimal({value}, {rendered}, false)");
            }
            self.specials.insert(annotation.to_owned());
            return format!("{annotation}({value}, {rendered})");
        }

        if let Some(annotation) = schema.get(ITEM_PARSER_KEY).and_then(Value::as_str) {
            assert_eq!(
                schema.get("type").and_then(Value::as_str),
                Some("array"),
                "an x-marduk-item-parser annotation needs an array property"
            );
            let index = if depth == 0 {
                "index".to_owned()
            } else {
                format!("index{depth}")
            };
            let mut item = schema.get("items").expect("array items").clone();
            item.as_object_mut()
                .expect("array item schema")
                .insert(PARSER_KEY.to_owned(), Value::String(annotation.to_owned()));
            let item_expr = self.value_expr(&item, "entry", &path.item(&index), depth + 1);
            self.specials.insert("list".to_owned());
            return format!("list({value}, {rendered}).map((entry, {index}) => {item_expr})");
        }

        let schema = if is_nullable(schema) {
            non_null(schema)
        } else {
            schema.clone()
        };
        let schema = &schema;
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let rust = reference
                .rsplit('/')
                .next()
                .expect("$ref names a definition");
            let name = ts_name(rust);
            if SPECIAL_DEFS.contains(&rust) {
                self.specials.insert(format!("parse{name}"));
            }
            return format!("parse{name}({value}, {rendered})");
        }
        if let Some(values) = string_values(schema) {
            let literals: Vec<String> = values
                .iter()
                .map(|token| literal(&Value::String(token.clone())))
                .collect();
            self.specials.insert("oneOf".to_owned());
            return format!(
                "oneOf({value}, [{}] as const, {rendered})",
                literals.join(", ")
            );
        }
        match schema.get("type").and_then(Value::as_str) {
            Some("string") => {
                self.specials.insert("text".to_owned());
                format!("text({value}, {rendered})")
            }
            Some("boolean") => {
                self.specials.insert("bool".to_owned());
                format!("bool({value}, {rendered})")
            }
            Some("integer") => {
                self.specials.insert("integer".to_owned());
                match integer_max(schema) {
                    Some(max) => format!("integer({value}, {rendered}, {max})"),
                    None => format!("integer({value}, {rendered})"),
                }
            }
            Some("array") => {
                let index = if depth == 0 {
                    "index".to_owned()
                } else {
                    format!("index{depth}")
                };
                let item_path = path.item(&index);
                let item = self.value_expr(
                    schema.get("items").expect("array items"),
                    "entry",
                    &item_path,
                    depth + 1,
                );
                self.specials.insert("list".to_owned());
                format!("list({value}, {rendered}).map((entry, {index}) => {item})")
            }
            Some("object") => {
                // No unannotated inline object exists today; a free-form map is
                // handled by `parseProperties` through an annotation.
                panic!("an inline object property needs an x-marduk-parser annotation");
            }
            other => panic!("unsupported property type {other:?}"),
        }
    }

    fn emit_union(&mut self, name: &str, variants: &[Value], default: &str) -> String {
        let mut lines = vec!["  const object = record(value, field);".to_owned()];
        self.specials.insert("record".to_owned());
        self.specials.insert("WireFormatError".to_owned());
        match union_tag(variants) {
            Some(tag) => {
                lines.push(format!("  switch (object.{tag}) {{"));
                for variant in variants {
                    let properties = variant
                        .get("properties")
                        .and_then(Value::as_object)
                        .expect("variant properties");
                    let tag_value = properties[&tag]
                        .get("const")
                        .and_then(Value::as_str)
                        .expect("variant tag");
                    lines.push(format!(
                        "    case {}:",
                        literal(&Value::String(tag_value.to_owned()))
                    ));
                    let required: BTreeSet<&str> = variant
                        .get("required")
                        .and_then(Value::as_array)
                        .map(|names| names.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    let mut fields = vec![format!(
                        "        {tag}: {},",
                        literal(&Value::String(tag_value.to_owned()))
                    )];
                    for (property, schema) in properties {
                        if property == &tag {
                            continue;
                        }
                        let entry = self.field_entry(
                            property,
                            schema,
                            required.contains(property.as_str()),
                            "object",
                            0,
                        );
                        fields.push(format!("        {}", entry.trim_start()));
                    }
                    lines.push("      return {".to_owned());
                    lines.extend(fields);
                    lines.push("      };".to_owned());
                }
                lines.push(format!(
                    "    default:\n      throw new WireFormatError(`${{field}}.{tag}: unknown value`);"
                ));
                lines.push("  }".to_owned());
            }
            None => {
                lines.push("  let matched = 0;".to_owned());
                lines.push(format!("  let result: {name} | undefined;"));
                for variant in variants {
                    let body = self.object_body(variant, "object");
                    lines.push("  try {".to_owned());
                    lines.push("    result = (() => {".to_owned());
                    for line in body {
                        lines.push(format!("  {line}"));
                    }
                    lines.push(format!("    }})() as {name};"));
                    lines.push("    matched += 1;".to_owned());
                    lines.push("  } catch (error) {".to_owned());
                    lines.push(
                        "    if (!(error instanceof WireFormatError)) throw error;".to_owned(),
                    );
                    lines.push("  }".to_owned());
                }
                lines.push(
                    "  if (matched !== 1) {\n    throw new WireFormatError(`${field}: expected exactly one variant`);\n  }"
                        .to_owned(),
                );
                lines.push("  return result as {name};".to_owned());
            }
        }
        format!(
            "export function parse{name}(value: unknown, field = '{default}'): {name} {{\n{}\n}}\n",
            lines.join("\n")
        )
    }

    fn emit_extras(&mut self) -> String {
        self.types.insert("Operation".to_owned());
        self.types.insert("GameCapabilities".to_owned());
        self.types.insert("CatalogueIssue".to_owned());
        self.types.insert("UnresolvedLaunch".to_owned());
        self.specials.insert("list".to_owned());
        let mut out = String::new();
        out.push_str(
            "export function parseRecover(value: unknown, field = 'recover'): Operation | null {\n\
             \x20 if (value === null) {\n\
             \x20   return null;\n\
             \x20 }\n\
             \x20 return parseOperation(value, field);\n\
             }\n\n",
        );
        out.push_str(
            "export function parseGameCatalog(value: unknown, field = 'games'): GameCapabilities[] {\n\
             \x20 return list(value, field).map((entry, index) =>\n\
             \x20   parseGameCapabilities(entry, `${field}[${index}]`),\n\
             \x20 );\n\
             }\n\n",
        );
        out.push_str(
            "export function parseCatalogueIssues(value: unknown, field = 'catalogueIssues'): CatalogueIssue[] {\n\
             \x20 return list(value, field).map((entry, index) =>\n\
             \x20   parseCatalogueIssue(entry, `${field}[${index}]`),\n\
             \x20 );\n\
             }\n\n",
        );
        out.push_str(
            "export function parseUnresolvedLaunches(value: unknown, field = 'unresolvedLaunches'): UnresolvedLaunch[] {\n\
             \x20 return list(value, field).map((entry, index) =>\n\
             \x20   parseUnresolvedLaunch(entry, `${field}[${index}]`),\n\
             \x20 );\n\
             }\n",
        );
        out
    }
}

fn lower_camel(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn union_variants(schema: &Value) -> Option<&Vec<Value>> {
    ["oneOf", "anyOf"]
        .iter()
        .find_map(|keyword| schema.get(*keyword).and_then(Value::as_array))
}

fn is_nullable(schema: &Value) -> bool {
    if schema
        .get("type")
        .and_then(Value::as_array)
        .is_some_and(|types| types.iter().any(|kind| kind.as_str() == Some("null")))
    {
        return true;
    }
    union_variants(schema).is_some_and(|variants| {
        variants
            .iter()
            .any(|variant| variant.get("type").and_then(Value::as_str) == Some("null"))
    })
}

fn non_null(schema: &Value) -> Value {
    if let Some(types) = schema.get("type").and_then(Value::as_array) {
        let mut kept: Vec<Value> = types
            .iter()
            .filter(|kind| kind.as_str() != Some("null"))
            .cloned()
            .collect();
        if kept.len() == 1 {
            let mut object = schema.as_object().expect("schema object").clone();
            object.insert("type".to_owned(), kept.remove(0));
            return Value::Object(object);
        }
    }
    if let Some(variants) = union_variants(schema) {
        let kept: Vec<Value> = variants
            .iter()
            .filter(|variant| variant.get("type").and_then(Value::as_str) != Some("null"))
            .cloned()
            .collect();
        if kept.len() == 1 {
            return kept.into_iter().next().expect("one variant");
        }
        return json!({ "anyOf": kept });
    }
    schema.clone()
}

fn enum_array(rust_name: &str) -> Option<&'static str> {
    ENUM_ARRAYS
        .iter()
        .find(|(name, _)| *name == rust_name)
        .map(|(_, array)| *array)
}

fn union_tag(variants: &[Value]) -> Option<String> {
    let first = variants.first()?.get("properties")?.as_object()?;
    for (property, schema) in first {
        if schema.get("const").and_then(Value::as_str).is_none() {
            continue;
        }
        let mut seen = BTreeSet::new();
        let tagged = variants.iter().all(|variant| {
            variant
                .get("properties")
                .and_then(|properties| properties.get(property))
                .and_then(|value| value.get("const"))
                .and_then(Value::as_str)
                .is_some_and(|value| seen.insert(value.to_owned()))
        });
        if tagged {
            return Some(property.clone());
        }
    }
    None
}

fn integer_max(schema: &Value) -> Option<u64> {
    if let Some(maximum) = schema.get("maximum").and_then(Value::as_u64) {
        return Some(maximum);
    }
    match schema.get("format").and_then(Value::as_str) {
        Some("uint8") => Some(255),
        Some("uint16") => Some(65_535),
        Some("uint32") => Some(4_294_967_295),
        _ => None,
    }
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
fn wire_enums_match_schema() {
    let schema_text = fs::read_to_string(schema_path()).expect("read the wire schema");
    let schema: Value = serde_json::from_str(&schema_text).expect("parse the wire schema");
    let emitted = emit_enums(&schema);

    let path = enums_path();
    if std::env::var("UPDATE_WIRE_BINDINGS").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create the bindings directory");
        }
        fs::write(&path, &emitted).expect("write the enum arrays");
        return;
    }

    let checked_in = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert_eq!(
        checked_in, emitted,
        "client wire enum arrays drifted; rerun with UPDATE_WIRE_BINDINGS=1"
    );
}

#[test]
fn wire_parsers_match_schema() {
    let schema_text = fs::read_to_string(schema_path()).expect("read the wire schema");
    let schema: Value = serde_json::from_str(&schema_text).expect("parse the wire schema");
    let emitted = emit_parsers(&schema);

    let path = parsers_path();
    if std::env::var("UPDATE_WIRE_BINDINGS").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create the bindings directory");
        }
        fs::write(&path, &emitted).expect("write the parsers");
        return;
    }

    let checked_in = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert_eq!(
        checked_in, emitted,
        "client wire parsers drifted; rerun with UPDATE_WIRE_BINDINGS=1"
    );
}

#[test]
fn parser_emitter_switches_on_a_tagged_union() {
    let mut emitter = ParserEmitter {
        types: BTreeSet::new(),
        enums: BTreeSet::new(),
        specials: BTreeSet::new(),
    };
    let emitted = emitter.emit_union(
        "Shape",
        &[
            json!({
                "type": "object",
                "required": ["kind", "name"],
                "properties": {
                    "kind": { "const": "named", "type": "string" },
                    "name": { "type": "string" },
                },
            }),
            json!({
                "type": "object",
                "required": ["kind"],
                "properties": { "kind": { "const": "empty", "type": "string" } },
            }),
        ],
        "shape",
    );
    assert!(emitted.contains("switch (object.kind)"), "{emitted}");
    assert!(emitted.contains("case \"named\":"), "{emitted}");
    assert!(
        emitted.contains("text(object.name, `${field}.name`)"),
        "{emitted}"
    );
    assert!(
        emitted.contains("`${field}.kind: unknown value`"),
        "{emitted}"
    );
}

#[test]
fn parser_emitter_requires_exactly_one_untagged_variant() {
    let mut emitter = ParserEmitter {
        types: BTreeSet::new(),
        enums: BTreeSet::new(),
        specials: BTreeSet::new(),
    };
    let emitted = emitter.emit_union(
        "Shape",
        &[
            json!({ "type": "object", "required": ["a"], "properties": { "a": { "type": "string" } } }),
            json!({ "type": "object", "required": ["b"], "properties": { "b": { "type": "boolean" } } }),
        ],
        "shape",
    );
    assert!(emitted.contains("let matched = 0;"), "{emitted}");
    assert!(emitted.contains("if (matched !== 1)"), "{emitted}");
    assert!(
        emitted.contains("expected exactly one variant"),
        "{emitted}"
    );
}

#[test]
fn parser_emitter_maps_integer_formats_to_bounds() {
    assert_eq!(
        integer_max(&json!({ "type": "integer", "format": "uint8" })),
        Some(255)
    );
    assert_eq!(
        integer_max(&json!({ "type": "integer", "format": "uint16" })),
        Some(65_535)
    );
    assert_eq!(
        integer_max(&json!({ "type": "integer", "format": "uint32" })),
        Some(4_294_967_295)
    );
    assert_eq!(
        integer_max(&json!({ "type": "integer", "format": "uint64" })),
        None
    );
}

#[test]
fn enum_values_flatten_documented_variants() {
    let documented = json!({
        "oneOf": [
            { "enum": ["a", "b"] },
            { "const": "c", "description": "a documented variant" },
        ],
    });
    assert_eq!(
        string_values(&documented),
        Some(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()])
    );
    assert_eq!(
        string_values(&json!({ "oneOf": [{ "type": "object" }] })),
        None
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
