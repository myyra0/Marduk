use super::{Context, Package, Plan, Refusal};

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[Package<'_>],
    _dependencies: &[(&str, &str)],
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
