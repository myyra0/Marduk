use super::{Context, Package, Plan, Refusal, RelativePath};

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[Package<'_>],
    _stock_packs: &[RelativePath],
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
