use super::*;
use dualfile_core::ops::transfer::{Plan, LIMIT};
use std::collections::VecDeque;

pub(super) struct Stored {
    pub plan: Plan,
    pub source: Weak<dyn Vfs>,
    pub target: Weak<dyn Vfs>,
}

#[derive(Default)]
pub(super) struct Store(Mutex<VecDeque<(String, Stored)>>);

fn invalid() -> UiError {
    UiError::new(
        "invalidInput",
        "Ungültiger oder abgelaufener Übertragungsplan",
    )
}

impl Store {
    fn insert(&self, stored: Stored) -> serde_json::Value {
        let token = token_text(ops::new_token());
        let dto = serde_json::json!({"token": token, "rows": stored.plan.rows, "available": stored.plan.available});
        let mut plans = lock(&self.0);
        plans.push_back((token, stored));
        if plans.len() > 8 {
            plans.pop_front();
        }
        dto
    }

    fn take(&self, token: &str) -> Result<Stored, UiError> {
        let mut plans = lock(&self.0);
        let index = plans
            .iter()
            .position(|(id, _)| id == token)
            .ok_or_else(invalid)?;
        Ok(plans.remove(index).ok_or_else(invalid)?.1)
    }
}

impl AppState {
    pub fn plan_transfer(
        &self,
        sources: &[String],
        destination: &str,
        moving: bool,
    ) -> Result<serde_json::Value, UiError> {
        let paths = self.paths(&sources[..sources.len().min(LIMIT)])?;
        reject_roots(&paths)?;
        reject_archive_writes(&paths)?;
        let parent = paths[0].parent().ok_or_else(invalid)?;
        if paths.iter().any(|p| p.parent().as_ref() != Some(&parent)) {
            return Err(invalid());
        }
        let destination = self.path(destination)?;
        reject_archive_writes(std::slice::from_ref(&destination))?;
        let sv = self.source_vfs(&paths)?;
        let dv = self.vfs(&destination)?;
        let roots = [
            self.exclusion_root(&parent),
            self.exclusion_root(&destination),
        ];
        let profile = self.name_profile(&destination);
        let settings = self.load_core_settings().0;
        let verify = crate::verification::mode(&destination, settings.verify_policy);
        let plan = Plan::new(
            &*sv,
            &*dv,
            &paths,
            destination,
            moving,
            verify,
            profile,
            (&settings.exclusions, roots),
        );
        Ok(self.transfers.insert(Stored {
            plan,
            source: Arc::downgrade(&sv),
            target: Arc::downgrade(&dv),
        }))
    }

    pub fn edit_transfer(
        &self,
        token: &str,
        index: usize,
        name: String,
    ) -> Result<serde_json::Value, UiError> {
        let mut stored = self.transfers.take(token)?;
        let dv = self.vfs(&stored.plan.destination)?;
        if !stored.target.ptr_eq(&Arc::downgrade(&dv))
            || !stored
                .plan
                .edit(index, name, &*dv, &self.load_core_settings().0.exclusions)
        {
            return Err(invalid());
        }
        Ok(self.transfers.insert(stored))
    }

    pub fn run_transfer(&self, token: &str, indices: &[usize]) -> Result<u64, UiError> {
        let mut stored = self.transfers.take(token)?;
        if !stored.plan.select(indices) {
            return Err(invalid());
        }
        if stored
            .target
            .upgrade()
            .is_some_and(|target| !stored.plan.fits(&*target))
        {
            return Err(UiError::new(
                "noSpace",
                "Die Auswahl passt nicht auf das Ziel",
            ));
        }
        let sources = stored
            .plan
            .rows
            .iter()
            .map(|r| vpath_text(&r.source))
            .collect::<Vec<_>>();
        let dest = vpath_text(&stored.plan.destination);
        self.transfer(&sources, &dest, stored.plan.moving, None, Some(stored))
    }
}
