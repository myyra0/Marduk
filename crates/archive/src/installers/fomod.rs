use std::{collections::BTreeMap, sync::Arc};

use marduk_core::{
    installer::{
        Condition, DependencyState, FileMapping, GroupCardinality, InstallerDefinition,
        InstallerError, InstallerFormat, InstallerGroup, InstallerOption, InstallerStep,
        MappingPaths, OptionState, OptionStateRule,
    },
    targets::RelativePath,
};
use quick_xml::{
    Reader, XmlVersion,
    events::{BytesDecl, BytesStart, BytesText, Event, attributes::Attributes},
};

const MAX_SOURCE_BYTES: usize = 4 * 1024 * 1024;
const MAX_NODES: usize = 65_536;
const MAX_DEPTH: usize = 32;
const MAX_OPTIONS: usize = 4_096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bom {
    None,
    Utf8,
    LittleEndian,
    BigEndian,
}

struct Parser<'a> {
    reader: Reader<&'a [u8]>,
    bom: Bom,
    nodes: usize,
    depth: usize,
    declaration: u32,
    options: usize,
    seen_declaration: bool,
}

/// Returns the marker's index in the admitted names.
pub fn detect_fomod_marker(names: &[RelativePath]) -> Result<Option<usize>, InstallerError> {
    let mut marker = None;
    let mut scripted = false;

    for (index, name) in names.iter().enumerate() {
        let components: Vec<&str> = name.as_str().split('/').collect();
        if components.len() < 2 || components.len() > 3 {
            continue;
        }
        let directory = components[components.len() - 2];
        if !directory.eq_ignore_ascii_case("fomod") {
            continue;
        }
        let file = components[components.len() - 1];
        if file.eq_ignore_ascii_case("moduleconfig.xml") {
            if marker.is_some() {
                return Err(InstallerError::UnsupportedInstaller);
            }
            marker = Some(index);
        } else if file.eq_ignore_ascii_case("script.cs") || file.eq_ignore_ascii_case("script.dll")
        {
            scripted = true;
        }
    }

    if marker.is_some() {
        Ok(marker)
    } else if scripted {
        Err(InstallerError::UnsupportedInstaller)
    } else {
        Ok(None)
    }
}

pub fn parse_fomod(
    xml: &[u8],
    names: &[RelativePath],
) -> Result<InstallerDefinition, InstallerError> {
    let root = match detect_fomod_marker(names)? {
        Some(index) => enclosing_root(names[index].as_str()),
        None => String::new(),
    };
    let (text, bom) = decode(xml)?;
    let mut parser = Parser {
        reader: Reader::from_str(&text),
        bom,
        nodes: 0,
        depth: 0,
        declaration: 0,
        options: 0,
        seen_declaration: false,
    };
    parser.reader.config_mut().expand_empty_elements = true;
    parser.reader.config_mut().check_end_names = true;
    parser.reader.config_mut().check_comments = true;
    parser.parse_document(&root)
}

fn enclosing_root(marker: &str) -> String {
    let mut components: Vec<&str> = marker.split('/').collect();
    components.truncate(components.len().saturating_sub(2));
    components.join("/")
}

fn decode(xml: &[u8]) -> Result<(String, Bom), InstallerError> {
    if xml.len() > MAX_SOURCE_BYTES {
        return Err(InstallerError::UnsupportedInstaller);
    }
    let (bom, body) = if let Some(body) = xml.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        (Bom::Utf8, body)
    } else if let Some(body) = xml.strip_prefix(&[0xff, 0xfe]) {
        (Bom::LittleEndian, body)
    } else if let Some(body) = xml.strip_prefix(&[0xfe, 0xff]) {
        (Bom::BigEndian, body)
    } else {
        (Bom::None, xml)
    };

    let text = match bom {
        Bom::LittleEndian | Bom::BigEndian => {
            if body.len() % 2 != 0 {
                return Err(InstallerError::UnsupportedInstaller);
            }
            let units = body.chunks_exact(2).map(|pair| {
                if bom == Bom::LittleEndian {
                    u16::from_le_bytes([pair[0], pair[1]])
                } else {
                    u16::from_be_bytes([pair[0], pair[1]])
                }
            });
            let mut text = String::with_capacity(body.len().min(MAX_SOURCE_BYTES));
            for decoded in char::decode_utf16(units) {
                let character = decoded.map_err(|_| InstallerError::UnsupportedInstaller)?;
                let mut buffer = [0u8; 4];
                let encoded = character.encode_utf8(&mut buffer);
                let length = text
                    .len()
                    .checked_add(encoded.len())
                    .ok_or(InstallerError::UnsupportedInstaller)?;
                if length > MAX_SOURCE_BYTES {
                    return Err(InstallerError::UnsupportedInstaller);
                }
                text.push_str(encoded);
            }
            text
        }
        Bom::None | Bom::Utf8 => std::str::from_utf8(body)
            .map_err(|_| InstallerError::UnsupportedInstaller)?
            .to_owned(),
    };

    if text.contains('\0') {
        return Err(InstallerError::UnsupportedInstaller);
    }
    Ok((text, bom))
}
impl<'a> Parser<'a> {
    fn read(&mut self) -> Result<Event<'a>, InstallerError> {
        let event = self
            .reader
            .read_event()
            .map_err(|_| InstallerError::UnsupportedInstaller)?;
        if let Event::Start(start) | Event::Empty(start) = &event {
            validate_attributes(start)?;
        }
        match &event {
            Event::Start(_) => {
                self.nodes += 1;
                self.depth += 1;
                if self.nodes > MAX_NODES || self.depth > MAX_DEPTH {
                    return Err(InstallerError::UnsupportedInstaller);
                }
            }
            Event::Empty(_) => {
                self.nodes += 1;
                if self.nodes > MAX_NODES {
                    return Err(InstallerError::UnsupportedInstaller);
                }
            }
            Event::End(_) => {
                self.depth = self
                    .depth
                    .checked_sub(1)
                    .ok_or(InstallerError::UnsupportedInstaller)?;
            }
            _ => {}
        }
        Ok(event)
    }

    fn parse_document(&mut self, root: &str) -> Result<InstallerDefinition, InstallerError> {
        let mut leading = true;
        let definition = loop {
            match self.read()? {
                Event::Decl(declaration) => {
                    if !leading || self.seen_declaration || self.depth != 0 {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    self.check_declaration(&declaration)?;
                    self.seen_declaration = true;
                    leading = false;
                }
                Event::Comment(_) | Event::PI(_) => {
                    leading = false;
                }
                Event::Text(text) => {
                    if !whitespace(&text) {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    leading = false;
                }
                Event::Start(start) if tag(&start) == "config" => {
                    break self.parse_config(root)?;
                }
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        };

        loop {
            match self.read()? {
                Event::Comment(_) | Event::PI(_) => {}
                Event::Text(text) if whitespace(&text) => {}
                Event::Eof => return Ok(definition),
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    /// Enforces the `XMLDecl` production: ordered, single `version`, `encoding`
    /// and `standalone` pseudo-attributes with no others.
    fn check_declaration(&self, declaration: &BytesDecl) -> Result<(), InstallerError> {
        let mut version = false;
        let mut encoding = false;
        let mut standalone = false;
        for (index, attribute) in Attributes::new(declaration.as_ref(), 3).enumerate() {
            let attribute = attribute.map_err(|_| InstallerError::UnsupportedInstaller)?;
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| InstallerError::UnsupportedInstaller)?;
            match (index, attribute.key.as_ref()) {
                (0, "version") => {
                    if value != "1.0" {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    version = true;
                }
                (_, "encoding") if version && !encoding && !standalone => {
                    if !self.encoding_allowed(&value) {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    encoding = true;
                }
                (_, "standalone") if version && !standalone => {
                    if value != "yes" && value != "no" {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    standalone = true;
                }
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
        if version {
            Ok(())
        } else {
            Err(InstallerError::UnsupportedInstaller)
        }
    }

    fn encoding_allowed(&self, encoding: &str) -> bool {
        match self.bom {
            Bom::LittleEndian => {
                encoding.eq_ignore_ascii_case("UTF-16") || encoding.eq_ignore_ascii_case("UTF-16LE")
            }
            Bom::BigEndian => {
                encoding.eq_ignore_ascii_case("UTF-16") || encoding.eq_ignore_ascii_case("UTF-16BE")
            }
            Bom::None | Bom::Utf8 => encoding.eq_ignore_ascii_case("UTF-8"),
        }
    }

    fn parse_config(&mut self, root: &str) -> Result<InstallerDefinition, InstallerError> {
        let mut definition = InstallerDefinition {
            format: InstallerFormat::Fomod,
            dependency: None,
            required_files: Vec::new(),
            steps: Vec::new(),
        };
        let mut seen_dependency = false;
        let mut seen_required = false;
        let mut seen_steps = false;
        let mut seen_conditional = false;

        loop {
            match self.read()? {
                Event::Start(start) => {
                    if tag(&start) == "moduleDependencies" {
                        if seen_dependency {
                            return Err(InstallerError::UnsupportedInstaller);
                        }
                        seen_dependency = true;
                        definition.dependency = Some(self.parse_composite(start)?);
                    } else if tag(&start) == "requiredInstallFiles" {
                        if seen_required {
                            return Err(InstallerError::UnsupportedInstaller);
                        }
                        seen_required = true;
                        definition
                            .required_files
                            .extend(self.parse_files(start, root)?);
                    } else if tag(&start) == "installSteps" {
                        if seen_steps {
                            return Err(InstallerError::UnsupportedInstaller);
                        }
                        seen_steps = true;
                        definition.steps = self.parse_install_steps(start, root)?;
                    } else if tag(&start) == "conditionalFileInstalls" {
                        if seen_conditional {
                            return Err(InstallerError::UnsupportedInstaller);
                        }
                        seen_conditional = true;
                        definition
                            .required_files
                            .extend(self.parse_conditional_files(start, root)?);
                    } else {
                        self.skip_element()?;
                    }
                }
                Event::End(_) => return Ok(definition),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_install_steps(
        &mut self,
        start: BytesStart,
        root: &str,
    ) -> Result<Vec<InstallerStep>, InstallerError> {
        let order = parse_order(self.attribute(&start, "order")?)?;
        let mut steps = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "installStep" => {
                    steps.push(self.parse_step(child, root)?);
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    let labels: Vec<String> = steps.iter().map(|step| step.label.clone()).collect();
                    apply_display_orders(&mut steps, &labels, &order);
                    return Ok(steps);
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_step(
        &mut self,
        start: BytesStart,
        root: &str,
    ) -> Result<InstallerStep, InstallerError> {
        let label = self.attribute(&start, "name")?.unwrap_or_default();
        let mut visible_if = None;
        let mut groups = Vec::new();
        let mut seen_visible = false;
        let mut seen_groups = false;
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "visible" => {
                    if seen_visible {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_visible = true;
                    visible_if = Some(self.parse_visible(child)?);
                }
                Event::Start(child) if tag(&child) == "optionalFileGroups" => {
                    if seen_groups {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_groups = true;
                    groups = self.parse_groups(child, root)?;
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    return Ok(InstallerStep {
                        label,
                        display_order: 0,
                        visible_if,
                        groups,
                    });
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_visible(&mut self, start: BytesStart) -> Result<Condition, InstallerError> {
        let operator = self.attribute(&start, "operator")?.unwrap_or_default();
        let mut dependencies = Vec::new();
        let mut nested = None;
        let mut seen_nested = false;
        loop {
            match self.read()? {
                Event::Start(child) => {
                    if tag(&child) == "dependencies" {
                        if seen_nested {
                            return Err(InstallerError::UnsupportedInstaller);
                        }
                        seen_nested = true;
                        nested = Some(self.parse_composite(child)?);
                    } else {
                        dependencies.push(self.parse_dependency(child)?);
                    }
                }
                Event::End(_) => {
                    if nested.is_some() && !dependencies.is_empty() {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    if let Some(condition) = nested {
                        return Ok(condition);
                    }
                    return composite(&operator, dependencies);
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_groups(
        &mut self,
        start: BytesStart,
        root: &str,
    ) -> Result<Vec<InstallerGroup>, InstallerError> {
        let order = parse_order(self.attribute(&start, "order")?)?;
        let mut groups = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "group" => {
                    groups.push(self.parse_group(child, root)?);
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    let labels: Vec<String> =
                        groups.iter().map(|group| group.label.clone()).collect();
                    apply_display_orders(&mut groups, &labels, &order);
                    return Ok(groups);
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_group(
        &mut self,
        start: BytesStart,
        root: &str,
    ) -> Result<InstallerGroup, InstallerError> {
        let label = self.attribute(&start, "name")?.unwrap_or_default();
        let group_type = self
            .attribute(&start, "type")?
            .unwrap_or_else(|| "SelectAny".to_owned());
        let cardinality = parse_cardinality(&group_type)?;
        let mut options = Vec::new();
        let mut seen_plugins = false;
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "plugins" => {
                    if seen_plugins {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_plugins = true;
                    options = self.parse_plugins(child, root)?;
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    return Ok(InstallerGroup {
                        label,
                        display_order: 0,
                        cardinality,
                        options,
                    });
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_plugins(
        &mut self,
        start: BytesStart,
        root: &str,
    ) -> Result<Vec<InstallerOption>, InstallerError> {
        let order = parse_order(self.attribute(&start, "order")?)?;
        let mut options = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "plugin" => {
                    options.push(self.parse_option(child, root)?);
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    let labels: Vec<String> =
                        options.iter().map(|option| option.label.clone()).collect();
                    apply_display_orders(&mut options, &labels, &order);
                    return Ok(options);
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_option(
        &mut self,
        start: BytesStart,
        root: &str,
    ) -> Result<InstallerOption, InstallerError> {
        self.options += 1;
        if self.options > MAX_OPTIONS {
            return Err(InstallerError::UnsupportedInstaller);
        }
        let label = self.attribute(&start, "name")?.unwrap_or_default();
        let mut files = Vec::new();
        let mut flags = BTreeMap::new();
        let mut state = OptionStateRule::Static(OptionState::Optional);
        let mut seen_files = false;
        let mut seen_flags = false;
        let mut seen_state = false;
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "files" => {
                    if seen_files {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_files = true;
                    files = self.parse_files(child, root)?;
                }
                Event::Start(child) if tag(&child) == "conditionFlags" => {
                    if seen_flags {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_flags = true;
                    flags = self.parse_flags(child)?;
                }
                Event::Start(child) if tag(&child) == "typeDescriptor" => {
                    if seen_state {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_state = true;
                    state = self.parse_type_descriptor(child)?;
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    return Ok(InstallerOption {
                        label,
                        display_order: 0,
                        state,
                        files,
                        flags,
                    });
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_flags(
        &mut self,
        _start: BytesStart,
    ) -> Result<BTreeMap<String, String>, InstallerError> {
        let mut flags = BTreeMap::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "flag" => {
                    let name = self.attribute(&child, "name")?.unwrap_or_default();
                    let value = self.element_text()?;
                    if !name.is_empty() {
                        flags.insert(name, value.trim().to_owned());
                    }
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => return Ok(flags),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_type_descriptor(
        &mut self,
        _start: BytesStart,
    ) -> Result<OptionStateRule, InstallerError> {
        let mut simple = None;
        let mut conditional = None;
        let mut seen_descriptor = false;
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "type" => {
                    if seen_descriptor {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_descriptor = true;
                    let name = self
                        .attribute(&child, "name")?
                        .unwrap_or_else(|| "Optional".to_owned());
                    simple = Some(parse_state(&name)?);
                    self.skip_element()?;
                }
                Event::Start(child) if tag(&child) == "dependencyType" => {
                    if seen_descriptor {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_descriptor = true;
                    conditional = Some(self.parse_dependency_type(child)?);
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    return Ok(simple
                        .map(OptionStateRule::Static)
                        .or(conditional)
                        .unwrap_or(OptionStateRule::Static(OptionState::Optional)));
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_dependency_type(
        &mut self,
        _start: BytesStart,
    ) -> Result<OptionStateRule, InstallerError> {
        let mut default = OptionState::Optional;
        let mut patterns = Vec::new();
        let mut seen_default = false;
        let mut seen_patterns = false;
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "defaultType" => {
                    if seen_default {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_default = true;
                    let name = self
                        .attribute(&child, "name")?
                        .unwrap_or_else(|| "Optional".to_owned());
                    default = parse_state(&name)?;
                    self.skip_element()?;
                }
                Event::Start(child) if tag(&child) == "patterns" => {
                    if seen_patterns {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_patterns = true;
                    patterns = self.parse_patterns(child)?;
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => return Ok(OptionStateRule::Conditional { default, patterns }),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_patterns(
        &mut self,
        _start: BytesStart,
    ) -> Result<Vec<(Condition, OptionState)>, InstallerError> {
        let mut patterns = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "pattern" => {
                    if let Some(pattern) = self.parse_pattern(child)? {
                        patterns.push(pattern);
                    }
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => return Ok(patterns),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_pattern(
        &mut self,
        _start: BytesStart,
    ) -> Result<Option<(Condition, OptionState)>, InstallerError> {
        let mut condition = None;
        let mut state = None;
        let mut seen_dependencies = false;
        let mut seen_type = false;
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "dependencies" => {
                    if seen_dependencies {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_dependencies = true;
                    condition = Some(self.parse_composite(child)?);
                }
                Event::Start(child) if tag(&child) == "type" => {
                    if seen_type {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_type = true;
                    let name = self
                        .attribute(&child, "name")?
                        .unwrap_or_else(|| "Optional".to_owned());
                    state = Some(parse_state(&name)?);
                    self.skip_element()?;
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    return Ok(condition.zip(state));
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_conditional_files(
        &mut self,
        _start: BytesStart,
        root: &str,
    ) -> Result<Vec<FileMapping>, InstallerError> {
        let mut files = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "patterns" => {
                    files.extend(self.parse_conditional_patterns(child, root)?);
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => return Ok(files),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_conditional_patterns(
        &mut self,
        _start: BytesStart,
        root: &str,
    ) -> Result<Vec<FileMapping>, InstallerError> {
        let mut files = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "pattern" => {
                    files.extend(self.parse_conditional_pattern(child, root)?);
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => return Ok(files),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_conditional_pattern(
        &mut self,
        _start: BytesStart,
        root: &str,
    ) -> Result<Vec<FileMapping>, InstallerError> {
        let mut condition = None;
        let mut files = Vec::new();
        let mut seen_dependency = false;
        let mut seen_files = false;
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "dependencies" => {
                    if seen_dependency {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_dependency = true;
                    condition = Some(self.parse_composite(child)?);
                }
                Event::Start(child) if tag(&child) == "files" => {
                    if seen_files {
                        return Err(InstallerError::UnsupportedInstaller);
                    }
                    seen_files = true;
                    files = self.parse_files(child, root)?;
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => {
                    let Some(condition) = condition else {
                        return Err(InstallerError::UnsupportedInstaller);
                    };
                    let shared = Condition::Shared(Arc::new(condition));
                    for file in &mut files {
                        file.condition = Some(shared.clone());
                    }
                    return Ok(files);
                }
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_files(
        &mut self,
        _start: BytesStart,
        root: &str,
    ) -> Result<Vec<FileMapping>, InstallerError> {
        let mut files = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) if tag(&child) == "file" => {
                    files.push(self.parse_mapping(child, root, false)?);
                }
                Event::Start(child) if tag(&child) == "folder" => {
                    files.push(self.parse_mapping(child, root, true)?);
                }
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => return Ok(files),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_mapping(
        &mut self,
        start: BytesStart,
        root: &str,
        folder: bool,
    ) -> Result<FileMapping, InstallerError> {
        let source_text = self.attribute(&start, "source")?.unwrap_or_default();
        let destination = self.attribute(&start, "destination")?;
        let priority = self
            .attribute(&start, "priority")?
            .map(|value| {
                value
                    .parse::<i32>()
                    .map_err(|_| InstallerError::UnsupportedInstaller)
            })
            .transpose()?
            .unwrap_or(0);
        let always_install = self
            .attribute(&start, "alwaysInstall")?
            .is_some_and(|value| boolean(&value));
        let install_if_usable = self
            .attribute(&start, "installIfUsable")?
            .is_some_and(|value| boolean(&value));

        let paths = if folder {
            let source = if source_text.is_empty() {
                if root.is_empty() {
                    None
                } else {
                    Some(path(root)?)
                }
            } else {
                Some(resolve(source_text.as_str(), root)?)
            };
            let destination = match destination {
                None => {
                    if source_text.is_empty() {
                        None
                    } else {
                        Some(path(source_text.as_str())?)
                    }
                }
                Some(value) if value.is_empty() => None,
                Some(value) => Some(path(&value)?),
            };
            MappingPaths::Folder {
                source,
                destination,
            }
        } else {
            let source = resolve(source_text.as_str(), root)?;
            let destination = match destination {
                None => path(source_text.as_str())?,
                Some(value) if value.is_empty() => {
                    let normalized = normalize(source_text.as_str());
                    let name = normalized.rsplit('/').next().unwrap_or_default();
                    path(name)?
                }
                Some(value) => path(&value)?,
            };
            MappingPaths::File {
                source,
                destination,
            }
        };

        self.finish_element()?;
        let declaration = self.declaration;
        self.declaration = self.declaration.saturating_add(1);
        Ok(FileMapping {
            paths,
            priority,
            declaration,
            condition: None,
            always_install,
            install_if_usable,
        })
    }

    fn parse_composite(&mut self, start: BytesStart) -> Result<Condition, InstallerError> {
        self.check_attributes(&start, &["operator"])?;
        let operator = self.attribute(&start, "operator")?.unwrap_or_default();
        let mut dependencies = Vec::new();
        loop {
            match self.read()? {
                Event::Start(child) => dependencies.push(self.parse_dependency(child)?),
                Event::End(_) => return composite(&operator, dependencies),
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn parse_dependency(&mut self, start: BytesStart) -> Result<Condition, InstallerError> {
        if tag(&start) == "dependencies" {
            return self.parse_composite(start);
        }
        if tag(&start) == "fileDependency" {
            self.check_attributes(&start, &["file", "state"])?;
            let file = self.attribute(&start, "file")?.unwrap_or_default();
            let state = self
                .attribute(&start, "state")?
                .unwrap_or_else(|| "Active".to_owned());
            self.finish_element()?;
            return Ok(Condition::File {
                path: path(&file)?,
                state: parse_dependency_state(&state)?,
            });
        }
        if tag(&start) == "flagDependency" {
            self.check_attributes(&start, &["flag", "value"])?;
            let name = self.attribute(&start, "flag")?.unwrap_or_default();
            let value = self.attribute(&start, "value")?.unwrap_or_default();
            self.finish_element()?;
            return Ok(Condition::Flag { name, value });
        }
        Err(InstallerError::UnsupportedInstaller)
    }

    fn element_text(&mut self) -> Result<String, InstallerError> {
        let mut text = String::new();
        loop {
            match self.read()? {
                Event::Text(content) => {
                    text.push_str(&content.xml_content(XmlVersion::Implicit1_0))
                }
                Event::CData(content) => {
                    text.push_str(&content.xml_content(XmlVersion::Implicit1_0))
                }
                Event::GeneralRef(reference) => {
                    text.push(reference_char(&reference)?);
                }
                Event::Comment(_) | Event::PI(_) => {}
                Event::End(_) => return Ok(text),
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn finish_element(&mut self) -> Result<(), InstallerError> {
        loop {
            match self.read()? {
                Event::Text(text) if whitespace(&text) => {}
                Event::Comment(_) | Event::PI(_) => {}
                Event::End(_) => return Ok(()),
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn skip_element(&mut self) -> Result<(), InstallerError> {
        loop {
            match self.read()? {
                Event::Start(_) => self.skip_element()?,
                Event::End(_) => return Ok(()),
                Event::Text(_) | Event::CData(_) | Event::Comment(_) | Event::PI(_) => {}
                Event::GeneralRef(reference) => {
                    reference_char(&reference)?;
                }
                _ => return Err(InstallerError::UnsupportedInstaller),
            }
        }
    }

    fn attribute(&self, start: &BytesStart, name: &str) -> Result<Option<String>, InstallerError> {
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|_| InstallerError::UnsupportedInstaller)?;
            if attribute.key.as_ref() == name {
                return attribute
                    .normalized_value(XmlVersion::Implicit1_0)
                    .map(|value| Some(value.into_owned()))
                    .map_err(|_| InstallerError::UnsupportedInstaller);
            }
        }
        Ok(None)
    }

    fn check_attributes(&self, start: &BytesStart, allowed: &[&str]) -> Result<(), InstallerError> {
        for attribute in start.attributes() {
            let attribute = attribute.map_err(|_| InstallerError::UnsupportedInstaller)?;
            let raw = attribute.key.as_ref();
            if raw == "xmlns" || raw.starts_with("xmlns:") {
                continue;
            }
            if !allowed.contains(&raw) {
                return Err(InstallerError::UnsupportedInstaller);
            }
        }
        Ok(())
    }
}

fn tag<'a>(start: &'a BytesStart<'_>) -> &'a str {
    start.local_name().into_inner()
}

fn whitespace(text: &BytesText) -> bool {
    text.xml_content(XmlVersion::Implicit1_0)
        .chars()
        .all(char::is_whitespace)
}

fn path(value: &str) -> Result<RelativePath, InstallerError> {
    RelativePath::parse(&normalize(value)).map_err(|_| InstallerError::InvalidPath)
}

fn resolve(source: &str, root: &str) -> Result<RelativePath, InstallerError> {
    let source = normalize(source);
    if root.is_empty() {
        RelativePath::parse(&source).map_err(|_| InstallerError::InvalidPath)
    } else {
        RelativePath::parse(&format!("{root}/{source}")).map_err(|_| InstallerError::InvalidPath)
    }
}

fn normalize(value: &str) -> String {
    if value.contains('\\') {
        value.replace('\\', "/")
    } else {
        value.to_owned()
    }
}

/// Resolves every attribute value, including on elements the parser skips, so
/// a malformed reference is refused rather than silently tolerated.
fn validate_attributes(start: &BytesStart) -> Result<(), InstallerError> {
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|_| InstallerError::UnsupportedInstaller)?;
        attribute
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|_| InstallerError::UnsupportedInstaller)?;
    }
    Ok(())
}

fn parse_order(value: Option<String>) -> Result<String, InstallerError> {
    match value.as_deref() {
        None | Some("") | Some("Explicit") => Ok("Explicit".to_owned()),
        Some("Ascending") => Ok("Ascending".to_owned()),
        Some("Descending") => Ok("Descending".to_owned()),
        _ => Err(InstallerError::UnsupportedInstaller),
    }
}

fn boolean(value: &str) -> bool {
    value.eq_ignore_ascii_case("true") || value == "1"
}

fn composite(operator: &str, dependencies: Vec<Condition>) -> Result<Condition, InstallerError> {
    match operator {
        "" | "And" => Ok(Condition::And(dependencies)),
        "Or" => Ok(Condition::Or(dependencies)),
        _ => Err(InstallerError::UnsupportedInstaller),
    }
}

fn parse_dependency_state(value: &str) -> Result<DependencyState, InstallerError> {
    match value {
        "Active" => Ok(DependencyState::Active),
        "Inactive" => Ok(DependencyState::Inactive),
        "Missing" => Ok(DependencyState::Missing),
        _ => Err(InstallerError::UnsupportedInstaller),
    }
}

fn parse_cardinality(value: &str) -> Result<GroupCardinality, InstallerError> {
    match value {
        "SelectAny" => Ok(GroupCardinality::Any),
        "SelectAll" => Ok(GroupCardinality::All),
        "SelectExactlyOne" => Ok(GroupCardinality::ExactlyOne),
        "SelectAtMostOne" => Ok(GroupCardinality::AtMostOne),
        "SelectAtLeastOne" => Ok(GroupCardinality::AtLeastOne),
        _ => Err(InstallerError::UnsupportedInstaller),
    }
}

fn parse_state(value: &str) -> Result<OptionState, InstallerError> {
    match value {
        "Required" => Ok(OptionState::Required),
        "Recommended" => Ok(OptionState::Recommended),
        "Optional" => Ok(OptionState::Optional),
        "NotUsable" => Ok(OptionState::NotUsable),
        "CouldBeUsable" => Ok(OptionState::CouldBeUsable),
        _ => Err(InstallerError::UnsupportedInstaller),
    }
}

fn reference_char(reference: &quick_xml::events::BytesRef) -> Result<char, InstallerError> {
    if let Some(character) = reference
        .resolve_char_ref()
        .map_err(|_| InstallerError::UnsupportedInstaller)?
    {
        return Ok(character);
    }
    match reference.as_ref() {
        "amp" => Ok('&'),
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "apos" => Ok('\''),
        "quot" => Ok('"'),
        _ => Err(InstallerError::UnsupportedInstaller),
    }
}

fn apply_display_orders<T: DisplayOrder>(items: &mut [T], labels: &[String], order: &str) {
    let mut indices: Vec<usize> = (0..items.len()).collect();
    match order {
        "Ascending" => indices.sort_by(|left, right| {
            labels[*left]
                .to_ascii_lowercase()
                .cmp(&labels[*right].to_ascii_lowercase())
        }),
        "Descending" => indices.sort_by(|left, right| {
            labels[*right]
                .to_ascii_lowercase()
                .cmp(&labels[*left].to_ascii_lowercase())
        }),
        _ => {
            for (index, item) in items.iter_mut().enumerate() {
                item.set_display_order(index as u16);
            }
            return;
        }
    }
    for (rank, index) in indices.into_iter().enumerate() {
        items[index].set_display_order(rank as u16);
    }
}

trait DisplayOrder {
    fn set_display_order(&mut self, order: u16);
}

impl DisplayOrder for InstallerStep {
    fn set_display_order(&mut self, order: u16) {
        self.display_order = order;
    }
}

impl DisplayOrder for InstallerGroup {
    fn set_display_order(&mut self, order: u16) {
        self.display_order = order;
    }
}

impl DisplayOrder for InstallerOption {
    fn set_display_order(&mut self, order: u16) {
        self.display_order = order;
    }
}
