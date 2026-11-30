use super::{Context, Package, Plan, Refusal};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Build {
    B41,
    B42,
}

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[Package<'_>],
    _build: Build,
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
