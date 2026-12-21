//! The program status records of one terminal (`OSC 7501`).

use vte::program_status::ProgramState;
use vte::program_status::ProgramStatus;
use vte::program_status::ProgramStatusReport;

const MAX_RECORDS: usize = 256;

#[derive(Default)]
pub(crate) struct ProgramStatusRecords {
    /// By record id (empty for the root record), least recently updated first.
    records: Vec<(String, ProgramStatus)>,
}

impl ProgramStatusRecords {
    pub(crate) fn apply(&mut self, report: ProgramStatusReport) {
        let Some(status) = report.status else {
            self.records.retain(|(id, _)| !is_within(id, &report.id));
            return;
        };
        self.records.retain(|(id, _)| *id != report.id);
        if self.records.len() >= MAX_RECORDS {
            self.records.remove(0);
        }
        self.records.push((report.id, status));
    }

    /// The program exited or the shell is back at its prompt: only finished work stays.
    pub(crate) fn program_ended(&mut self) {
        self.records.retain(|(_, status)| is_finished(status.state));
    }

    /// The user has seen the finished work.
    pub(crate) fn acknowledge(&mut self) {
        self.records.retain(|(_, status)| !is_finished(status.state));
    }

    /// The record that most needs the user, the latest of equals, with `app` taken from
    /// its nearest ancestor when it has none.
    pub(crate) fn most_urgent(&self) -> Option<ProgramStatus> {
        let (id, status) = self.records.iter().max_by_key(|(_, status)| urgency(status.state))?;
        let mut status = status.clone();
        if status.app.is_none() {
            status.app = self
                .records
                .iter()
                .filter(|(ancestor, status)| status.app.is_some() && is_within(id, ancestor))
                .max_by_key(|(ancestor, _)| ancestor.len())
                .and_then(|(_, status)| status.app.clone());
        }
        Some(status)
    }
}

const fn is_finished(state: ProgramState) -> bool {
    matches!(state, ProgramState::Done | ProgramState::Error)
}

const fn urgency(state: ProgramState) -> u8 {
    match state {
        ProgramState::Idle => 0,
        ProgramState::Working => 1,
        ProgramState::Done => 2,
        ProgramState::Error => 3,
        ProgramState::Blocked => 4,
    }
}

/// Whether `id` is `ancestor` or beneath it; everything is within the root record.
fn is_within(id: &str, ancestor: &str) -> bool {
    ancestor.is_empty() || id.strip_prefix(ancestor).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: ProgramState, app: Option<&str>) -> ProgramStatus {
        ProgramStatus { state, kind: None, progress: None, app: app.map(str::to_owned), title: None, msg: None }
    }

    fn report(id: &str, state: ProgramState) -> ProgramStatusReport {
        ProgramStatusReport { id: id.to_owned(), status: Some(status(state, None)) }
    }

    fn clear(id: &str) -> ProgramStatusReport {
        ProgramStatusReport { id: id.to_owned(), status: None }
    }

    fn ids(records: &ProgramStatusRecords) -> Vec<&str> {
        records.records.iter().map(|(id, _)| id.as_str()).collect()
    }

    #[test]
    fn apply_replaces_a_record_whole() {
        let mut records = ProgramStatusRecords::default();
        records.apply(ProgramStatusReport {
            id: String::new(),
            status: Some(status(ProgramState::Working, Some("brew"))),
        });
        records.apply(report("a", ProgramState::Working));
        records.apply(report("", ProgramState::Done));

        assert_eq!(ids(&records), ["a", ""]);
        assert_eq!(records.records[1].1, status(ProgramState::Done, None));
    }

    #[test]
    fn apply_clear_removes_a_record_and_those_beneath_it() {
        let mut records = ProgramStatusRecords::default();
        for id in ["", "build", "build/test", "build/test/unit", "builder"] {
            records.apply(report(id, ProgramState::Working));
        }

        records.apply(clear("build/test"));
        assert_eq!(ids(&records), ["", "build", "builder"]);
        records.apply(clear("build"));
        assert_eq!(ids(&records), ["", "builder"]);
        records.apply(clear("missing"));
        assert_eq!(ids(&records), ["", "builder"]);
        records.apply(clear(""));
        assert!(records.records.is_empty());
    }

    #[test]
    fn apply_evicts_the_least_recently_updated_record_at_the_cap() {
        let mut records = ProgramStatusRecords::default();
        for index in 0..MAX_RECORDS {
            records.apply(report(&index.to_string(), ProgramState::Working));
        }
        records.apply(report("0", ProgramState::Done));
        records.apply(report("new", ProgramState::Working));

        assert_eq!(records.records.len(), MAX_RECORDS);
        assert_eq!(records.records[0].0, "2");
        assert!(ids(&records).contains(&"0"));
        assert!(!ids(&records).contains(&"1"));
    }

    #[test]
    fn program_ended_keeps_finished_work_and_acknowledge_drops_it() {
        let mut records = ProgramStatusRecords::default();
        records.apply(report("idle", ProgramState::Idle));
        records.apply(report("working", ProgramState::Working));
        records.apply(report("blocked", ProgramState::Blocked));
        records.apply(report("done", ProgramState::Done));
        records.apply(report("error", ProgramState::Error));

        records.acknowledge();
        assert_eq!(ids(&records), ["idle", "working", "blocked"]);

        records.apply(report("done", ProgramState::Done));
        records.apply(report("error", ProgramState::Error));
        records.program_ended();
        assert_eq!(ids(&records), ["done", "error"]);
    }

    #[test]
    fn most_urgent_prefers_what_needs_the_user_then_the_latest() {
        let mut records = ProgramStatusRecords::default();
        assert_eq!(records.most_urgent(), None);

        records.apply(report("", ProgramState::Idle));
        assert_eq!(records.most_urgent().unwrap().state, ProgramState::Idle);
        records.apply(report("a", ProgramState::Working));
        assert_eq!(records.most_urgent().unwrap().state, ProgramState::Working);
        records.apply(report("b", ProgramState::Done));
        assert_eq!(records.most_urgent().unwrap().state, ProgramState::Done);
        records.apply(report("c", ProgramState::Error));
        assert_eq!(records.most_urgent().unwrap().state, ProgramState::Error);
        records.apply(report("d", ProgramState::Blocked));
        records.apply(report("", ProgramState::Working));
        assert_eq!(records.most_urgent().unwrap().state, ProgramState::Blocked);

        let mut latest = status(ProgramState::Blocked, None);
        latest.msg = Some("latest".to_owned());
        records.apply(ProgramStatusReport { id: "e".to_owned(), status: Some(latest.clone()) });
        assert_eq!(records.most_urgent(), Some(latest));
    }

    #[test]
    fn most_urgent_inherits_app_from_the_nearest_ancestor() {
        let mut records = ProgramStatusRecords::default();
        records
            .apply(ProgramStatusReport { id: String::new(), status: Some(status(ProgramState::Idle, Some("root"))) });
        records.apply(report("deploy/eu", ProgramState::Blocked));
        assert_eq!(records.most_urgent().unwrap().app.as_deref(), Some("root"));

        records.apply(ProgramStatusReport {
            id: "deploy".to_owned(),
            status: Some(status(ProgramState::Idle, Some("deploy"))),
        });
        records.apply(ProgramStatusReport {
            id: "deployer".to_owned(),
            status: Some(status(ProgramState::Idle, Some("other"))),
        });
        assert_eq!(records.most_urgent().unwrap().app.as_deref(), Some("deploy"));

        records.apply(ProgramStatusReport {
            id: "deploy/eu".to_owned(),
            status: Some(status(ProgramState::Blocked, Some("own"))),
        });
        assert_eq!(records.most_urgent().unwrap().app.as_deref(), Some("own"));
    }

    #[test]
    fn is_within_follows_path_segments() {
        assert!(is_within("build", ""));
        assert!(is_within("", ""));
        assert!(is_within("build", "build"));
        assert!(is_within("build/test", "build"));
        assert!(!is_within("builder", "build"));
        assert!(!is_within("build", "build/test"));
        assert!(!is_within("", "build"));
    }
}
