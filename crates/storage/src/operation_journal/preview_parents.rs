use rusqlite::{OptionalExtension, Transaction, params};

use super::{
    DeployError, OperationId, OperationJournal, PlanId, RelativePath, RootIdentity, RootRole,
    decode_root, encode_root, row_id, sql_id,
};

/// The frozen all-or-nothing budget for one plan's creation records.
const MAX_PARENTS: usize = 4096;
const MAX_PATH_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewParent {
    pub role: RootRole,
    pub path: RelativePath,
    pub identity: RootIdentity,
}

/// Write the created empty Data parents in the plan's own transaction. A set
/// outside either budget is dropped whole: a partial record would claim less
/// ownership than the preview actually created.
pub(super) fn record_plan_preview_parents(
    transaction: &Transaction<'_>,
    plan: i64,
    parents: &[(RelativePath, RootIdentity)],
) -> Result<(), DeployError> {
    if !within_budget(parents) {
        return Ok(());
    }
    for (path, identity) in parents {
        transaction
            .execute(
                "INSERT OR REPLACE INTO plan_preview_parents \
                 (plan_id, role, path, identity) VALUES (?1, ?2, ?3, ?4)",
                params![
                    plan,
                    RootRole::Data.as_str(),
                    path.as_str(),
                    encode_root(identity).as_slice()
                ],
            )
            .map_err(|_| DeployError::Io)?;
    }
    Ok(())
}

fn within_budget(parents: &[(RelativePath, RootIdentity)]) -> bool {
    parents.len() <= MAX_PARENTS
        && parents
            .iter()
            .try_fold(0usize, |bytes, (path, _)| {
                bytes.checked_add(path.as_str().len())
            })
            .is_some_and(|bytes| bytes <= MAX_PATH_BYTES)
}

impl OperationJournal {
    pub fn preview_parents(&self, plan: PlanId) -> Result<Vec<PreviewParent>, DeployError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT role, path, identity FROM plan_preview_parents \
                 WHERE plan_id = ?1 ORDER BY path",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(plan.get())?], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        let mut parents = Vec::new();
        for row in rows {
            let (role, path, identity) = row.map_err(|_| DeployError::Io)?;
            if RootRole::from_token(&role) != Some(RootRole::Data) {
                return Err(DeployError::Io);
            }
            parents.push(PreviewParent {
                role: RootRole::Data,
                path: RelativePath::parse(&path).map_err(|_| DeployError::Io)?,
                identity: decode_root(&identity)?,
            });
        }
        Ok(parents)
    }

    pub fn preview_parent_plan(&self, deploy: OperationId) -> Result<Option<PlanId>, DeployError> {
        let plan: Option<i64> = self
            .connection
            .query_row(
                "SELECT plan_id FROM operations WHERE id = ?1 AND kind = 'deploy'",
                [sql_id(deploy.get())?],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        plan.map(|plan| PlanId::try_from_u64(row_id(plan)?))
            .transpose()
    }

    /// Whether a refused Apply already discarded this plan. A discarded plan
    /// deleted its creation receipts and can never be applied again.
    pub fn preview_parents_discarded(&self, plan: PlanId) -> Result<bool, DeployError> {
        self.connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM plan_preview_discards WHERE plan_id = ?1)",
                [sql_id(plan.get())?],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)
    }

    /// Drop a plan's creation records and mark it discarded without touching its
    /// intents or operation. A stale plan that can no longer be applied must
    /// stop vetoing cleanup.
    pub fn discard_preview_parents(&mut self, plan: PlanId) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let plan = sql_id(plan.get())?;
        transaction
            .execute(
                "INSERT OR IGNORE INTO plan_preview_discards (plan_id) VALUES (?1)",
                [plan],
            )
            .map_err(|_| DeployError::Io)?;
        transaction
            .execute(
                "DELETE FROM plan_preview_parents WHERE plan_id = ?1",
                [plan],
            )
            .map_err(|_| DeployError::Io)?;
        transaction
            .execute(
                "DELETE FROM plan_game_preview_parents WHERE plan_id = ?1",
                [plan],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// Persist GameRoot preview parents created during `preview_plan`.
    pub fn record_game_preview_parents(
        &mut self,
        plan: PlanId,
        parents: &[(RelativePath, RootIdentity)],
    ) -> Result<(), DeployError> {
        if !within_budget(parents) {
            return Ok(());
        }
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let plan_id = sql_id(plan.get())?;
        for (path, identity) in parents {
            transaction
                .execute(
                    "INSERT OR REPLACE INTO plan_game_preview_parents \
                     (plan_id, path, identity) VALUES (?1, ?2, ?3)",
                    params![plan_id, path.as_str(), encode_root(identity).as_slice()],
                )
                .map_err(|_| DeployError::Io)?;
        }
        transaction.commit().map_err(|_| DeployError::Io)
    }

    pub fn game_preview_parents(
        &self,
        plan: PlanId,
    ) -> Result<Vec<(RelativePath, RootIdentity)>, DeployError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT path, identity FROM plan_game_preview_parents \
                 WHERE plan_id = ?1 ORDER BY path",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(plan.get())?], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
            })
            .map_err(|_| DeployError::Io)?;
        let mut parents = Vec::new();
        for row in rows {
            let (path, identity) = row.map_err(|_| DeployError::Io)?;
            parents.push((
                RelativePath::parse(&path).map_err(|_| DeployError::Io)?,
                decode_root(&identity)?,
            ));
        }
        Ok(parents)
    }

    pub fn remove_game_preview_parent(
        &mut self,
        plan: PlanId,
        path: &RelativePath,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        transaction
            .execute(
                "DELETE FROM plan_game_preview_parents \
                 WHERE plan_id = ?1 AND path = ?2",
                params![sql_id(plan.get())?, path.as_str()],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// Drop one record after its directory was actually removed.
    pub fn remove_preview_parent(
        &mut self,
        plan: PlanId,
        parent: &PreviewParent,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        transaction
            .execute(
                "DELETE FROM plan_preview_parents \
                 WHERE plan_id = ?1 AND role = ?2 AND path = ?3",
                params![
                    sql_id(plan.get())?,
                    parent.role.as_str(),
                    parent.path.as_str()
                ],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// ASCII-folded Data intent paths of every other plan on the same root that
    /// has not been discarded. With `unclaimed_only`, a claimed plan (one that
    /// already has an operation) no longer holds a directory for a later Apply.
    /// The caller compares the paths with the recorded directories
    /// component-wise.
    pub fn live_preview_intents(
        &self,
        data: &RootIdentity,
        except: PlanId,
        unclaimed_only: bool,
    ) -> Result<Vec<String>, DeployError> {
        self.live_preview_intents_for(RootRole::Data, data, except, unclaimed_only)
    }

    /// Role-parameterized variant of [`Self::live_preview_intents`] supporting
    /// both `Data` and `GameRoot` preview-parent reclamation.
    pub fn live_preview_intents_for(
        &self,
        role: RootRole,
        root: &RootIdentity,
        except: PlanId,
        unclaimed_only: bool,
    ) -> Result<Vec<String>, DeployError> {
        let query = match role {
            RootRole::Data => {
                "SELECT DISTINCT intent.path FROM deployment_plans AS plan \
                 JOIN plan_intents AS intent ON intent.plan_id = plan.id \
                 WHERE plan.data = ?1 AND plan.id <> ?2 AND intent.role = ?3 \
                   AND NOT EXISTS (SELECT 1 FROM plan_preview_discards AS discard \
                                   WHERE discard.plan_id = plan.id) \
                   AND (?4 = 0 OR NOT EXISTS (SELECT 1 FROM operations AS operation \
                                   WHERE operation.plan_id = plan.id)) \
                 ORDER BY intent.path"
            }
            RootRole::GameRoot => {
                "SELECT DISTINCT intent.path FROM deployment_plans AS plan \
                 JOIN plan_intents AS intent ON intent.plan_id = plan.id \
                 WHERE plan.installation = ?1 AND plan.id <> ?2 AND intent.role = ?3 \
                   AND NOT EXISTS (SELECT 1 FROM plan_preview_discards AS discard \
                                   WHERE discard.plan_id = plan.id) \
                   AND (?4 = 0 OR NOT EXISTS (SELECT 1 FROM operations AS operation \
                                   WHERE operation.plan_id = plan.id)) \
                 ORDER BY intent.path"
            }
            _ => return Err(DeployError::UnsupportedTarget),
        };
        let mut statement = self
            .connection
            .prepare(query)
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map(
                params![
                    encode_root(root).as_slice(),
                    sql_id(except.get())?,
                    role.as_str(),
                    i64::from(u8::from(unclaimed_only))
                ],
                |row| row.get::<_, String>(0),
            )
            .map_err(|_| DeployError::Io)?;
        rows.map(|row| row.map(|path| path.to_ascii_lowercase()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| DeployError::Io)
    }
}

#[cfg(test)]
mod tests {
    use marduk_core::root_identity::NativeIdentity;

    use super::*;

    fn identity() -> RootIdentity {
        RootIdentity::from_adapter_evidence(NativeIdentity::Linux {
            fs_magic: 0,
            fs_id: [0; 16],
            tree_id: None,
            ino: 1,
            birth: (0, 0),
        })
    }

    #[test]
    fn creation_records_are_all_or_nothing() {
        let parent = |path: &str| (RelativePath::parse(path).unwrap(), identity());

        assert!(within_budget(&[parent("textures/a.dds")]));
        let too_many = (0..=MAX_PARENTS)
            .map(|index| parent(&format!("p{index}")))
            .collect::<Vec<_>>();
        assert!(!within_budget(&too_many));

        let long = RelativePath::parse(&"a".repeat(MAX_PATH_BYTES)).unwrap();
        assert!(within_budget(&[(long.clone(), identity())]));
        let second = RelativePath::parse("b").unwrap();
        assert!(!within_budget(&[(long, identity()), (second, identity())]));
    }
}
