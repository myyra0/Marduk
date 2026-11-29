use super::{
    DeployError, OperationId, OperationJournal, PlanId, RelativePath, RootIdentity, RootRole,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewParent {
    pub role: RootRole,
    pub path: RelativePath,
    pub identity: RootIdentity,
}

impl OperationJournal {
    pub fn preview_parents(&self, _plan: PlanId) -> Result<Vec<PreviewParent>, DeployError> {
        Ok(Vec::new())
    }

    pub fn preview_parent_plan(&self, _deploy: OperationId) -> Result<Option<PlanId>, DeployError> {
        Ok(None)
    }
}
