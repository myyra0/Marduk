use super::{Context, Package, Plan, Refusal};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edition {
    Classic,
    NextGen,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    Preserve,
    Profile,
}

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[Package<'_>],
    _edition: Edition,
    _order: Order,
    _external_menu_xmls: &[&str],
) -> Result<Plan, Refusal> {
    Err(Refusal::Unimplemented)
}
