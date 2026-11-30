use super::{Context, LoaderReview, Package, Plan, Refusal};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Consumer {
    PalSchema,
    SwapJson,
    Reunion,
}

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[(Consumer, Package<'_>)],
    _reviewed_consumers: &[LoaderReview<Consumer>],
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
