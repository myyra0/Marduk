use super::{Context, LoaderReview, Package, Plan, Refusal, RelativePath};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    Importer,
    ReturnOfModding,
}

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[(Format, Package<'_>)],
    _reviewed_loader: Option<&LoaderReview<RelativePath>>,
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
