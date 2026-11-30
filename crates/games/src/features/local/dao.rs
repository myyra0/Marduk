use super::{Context, Package, Plan, Refusal};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Loose,
    Override,
    Dazip,
}

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[(Format, Package<'_>)],
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
