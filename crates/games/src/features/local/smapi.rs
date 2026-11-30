use super::{Context, LoaderReview, Package, Plan, Refusal, RelativePath};

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[Package<'_>],
    _reviewed_loader: &LoaderReview<RelativePath>,
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
