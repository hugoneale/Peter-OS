//! Remembers what the user was last doing, for "What was I doing?".

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Task {
    Letter(PathBuf),
    File(PathBuf),
    Web(String),
    Money,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Activity {
    pub task: Task,
    /// Finishes the sentence "You were …".
    pub doing: String,
    pub at: DateTime<Local>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Recent(pub Vec<Activity>);

impl Recent {
    pub fn note(&mut self, task: Task, doing: impl Into<String>) {
        self.0.retain(|old| old.task != task);
        self.0.insert(0, Activity { task, doing: doing.into(), at: Local::now() });
        self.0.truncate(10);
    }

    pub fn last(&self) -> Option<&Activity> {
        self.0.first()
    }
}
