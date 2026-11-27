use super::{super::LoadOrderEntry, InspectedPlugin};

/// A precedence rule from caller-selected local data.
#[derive(Debug, PartialEq, Eq)]
pub struct OrderRule {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrderError {
    MissingMaster { plugin: String, master: String },
    Cycle { plugins: Vec<String> },
    InvalidOrder,
}

/// Propose profile rows without publishing. `implicit` is from the reviewed
/// installation's settings, not another install's live plugin list.
pub fn propose_order(
    _current: &[LoadOrderEntry],
    _plugins: &[InspectedPlugin],
    _implicit: &[String],
    _rules: &[OrderRule],
) -> Result<Vec<LoadOrderEntry>, OrderError> {
    Err(OrderError::InvalidOrder)
}

/// Check an order as supplied, before the separate checked settings Apply.
pub fn validate_order(
    _order: &[LoadOrderEntry],
    _plugins: &[InspectedPlugin],
    _implicit: &[String],
) -> Result<(), OrderError> {
    Err(OrderError::InvalidOrder)
}
