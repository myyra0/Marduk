//! Shared admitted-name validation for every supported container.
//!
//! Format parsers own decoding; this module owns the cross-format rules:
//! exact raw-name duplicates, ASCII-case-fold equivalence, mixed parent
//! spellings and file/directory overlaps.

use std::collections::{HashMap, HashSet};

use marduk_core::import::ArchiveError;

pub(crate) trait NamedEntry {
    fn entry_index(&self) -> usize;
    fn entry_raw_name(&self) -> &[u8];
    fn entry_spelling(&self) -> &str;
    fn entry_is_dir(&self) -> bool;
}

/// Validation pass 2a: an exact raw-name duplicate is never a last-wins entry.
pub(crate) fn validate_duplicate_names<T: NamedEntry>(records: &[T]) -> Result<(), ArchiveError> {
    let mut seen: HashSet<&[u8]> = HashSet::with_capacity(records.len());
    for record in records {
        if !seen.insert(record.entry_raw_name()) {
            return Err(ArchiveError::DuplicateRawName);
        }
    }
    Ok(())
}

/// Validation pass 2b: ASCII-folded equivalence, mixed parent spellings and
/// file/directory overlaps. Conflicts report the earliest earlier witness.
///
/// Claims live in a trie so a deep name stores each component once instead of
/// cloning every prefix. A directory-sized name budget therefore bounds the
/// claim map, not the number of prefixes times their length.
pub(crate) fn validate_conflicts<T: NamedEntry>(records: &[T]) -> Result<(), ArchiveError> {
    struct Claim {
        spelling: String,
        first: usize,
        is_dir: bool,
    }

    struct Node {
        children: HashMap<Box<[u8]>, usize>,
        claim: Claim,
    }

    fn fold(folded: &mut Vec<u8>, component: &str) {
        folded.clear();
        folded.extend(component.bytes().map(|byte| byte.to_ascii_lowercase()));
    }

    /// Claim one folded component below `parent`. The caller reuses `folded`
    /// so a lookup allocates nothing; only a new node stores its key once.
    fn claim(
        nodes: &mut Vec<Node>,
        parent: usize,
        component: &str,
        folded: &mut Vec<u8>,
        index: usize,
        is_dir: bool,
    ) -> Result<usize, ArchiveError> {
        fold(folded, component);
        if let Some(&child) = nodes[parent].children.get(folded.as_slice()) {
            let existing = &nodes[child].claim;
            if existing.is_dir != is_dir || existing.spelling != component {
                return Err(ArchiveError::ConflictingNames {
                    first: existing.first,
                    second: index,
                });
            }
            return Ok(child);
        }

        let child = nodes.len();
        nodes.push(Node {
            children: HashMap::new(),
            claim: Claim {
                spelling: component.to_owned(),
                first: index,
                is_dir,
            },
        });
        nodes[parent]
            .children
            .insert(folded.as_slice().into(), child);
        Ok(child)
    }

    let mut nodes = Vec::with_capacity(records.len());
    nodes.push(Node {
        children: HashMap::new(),
        claim: Claim {
            spelling: String::new(),
            first: 0,
            is_dir: true,
        },
    });

    let mut folded = Vec::new();
    for record in records {
        let mut parent = 0;
        let mut components = record.entry_spelling().split('/').peekable();
        while let Some(component) = components.next() {
            let is_dir = components.peek().is_some() || record.entry_is_dir();
            let child = claim(
                &mut nodes,
                parent,
                component,
                &mut folded,
                record.entry_index(),
                is_dir,
            )?;
            if components.peek().is_some() {
                parent = child;
            }
        }
    }
    Ok(())
}

/// 7z and TAR may spell separators as `\`; every validated name uses `/`.
pub(crate) fn normalize_separators(name: &str) -> String {
    if name.contains('\\') {
        name.replace('\\', "/")
    } else {
        name.to_owned()
    }
}
