use super::{Context, LoaderReview, Package, Plan, Refusal, RelativePath};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Intent {
    pub tool: RelativePath,
    pub deploy_ids: Vec<String>,
    pub launch_arg: &'static str,
}

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[Package<'_>],
    _manage_loose_archive_order: bool,
    _reviewed_tool: Option<&LoaderReview<RelativePath>>,
) -> Result<Plan<Option<Intent>>, Refusal> {
    Err(Refusal::Unimplemented)
}
