use super::{Context, Package, Plan, Refusal, RelativePath};

#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    pub package: Package<'a>,
    pub version: [u32; 3],
}

pub type DirectoryInputs = Vec<(&'static str, RelativePath)>;

pub fn plan(
    _context: Context<'_>,
    _low_to_high: &[Entry<'_>],
    _private_profile_dir: &RelativePath,
) -> Result<Plan<DirectoryInputs>, Refusal> {
    Err(Refusal::Unimplemented)
}
