//! The order of the tables in the Models view: the column that sorts them, and which way. A click
//! on a column name sorts by it, a second click turns the order around, and the choice is kept.

use super::Models;
use crate::hook;
use gpui_kit::Context;
use serde_json::json;
use std::cmp::Ordering;

const SETTING: &str = "ui.modelsSort";

/// How many column names a table can have.
pub const HEADS: usize = Column::ALL.len();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Model,
    Accuracy,
    Speed,
    Size,
}

impl Column {
    pub const ALL: [Column; 4] = [Column::Model, Column::Accuracy, Column::Speed, Column::Size];

    pub fn key(self) -> &'static str {
        match self {
            Column::Model => "model",
            Column::Accuracy => "accuracy",
            Column::Speed => "speed",
            Column::Size => "size",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Column::Model => "Model",
            Column::Accuracy => "Accuracy",
            Column::Speed => "Speed",
            Column::Size => "Size",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sort {
    pub column: Column,
    /// From A to Z, or from the lowest value to the highest.
    pub rising: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self::first(Column::Size)
    }
}

impl Sort {
    /// The order of the first click on `column`: names from A, the smallest download, and the
    /// best accuracy and speed first.
    fn first(column: Column) -> Self {
        Self {
            column,
            rising: matches!(column, Column::Model | Column::Size),
        }
    }

    pub fn clicked(self, column: Column) -> Self {
        if self.column == column {
            Self {
                rising: !self.rising,
                ..self
            }
        } else {
            Self::first(column)
        }
    }

    pub fn key(self) -> String {
        let way = if self.rising { "up" } else { "down" };
        format!("{}-{way}", self.column.key())
    }

    pub fn from_key(key: &str) -> Option<Self> {
        let (column, way) = key.split_once('-')?;
        let column = Column::ALL.into_iter().find(|c| c.key() == column)?;
        match way {
            "up" => Some(true),
            "down" => Some(false),
            _ => None,
        }
        .map(|rising| Self { column, rising })
    }

    /// The order in words, such as "smallest first".
    pub fn words(self) -> &'static str {
        match (self.column, self.rising) {
            (Column::Model, true) => "A to Z",
            (Column::Model, false) => "Z to A",
            (Column::Accuracy, true) => "least accurate first",
            (Column::Accuracy, false) => "most accurate first",
            (Column::Speed, true) => "slowest first",
            (Column::Speed, false) => "fastest first",
            (Column::Size, true) => "smallest first",
            (Column::Size, false) => "largest first",
        }
    }
}

/// What a row is sorted by.
pub struct Keys<'a> {
    pub name: &'a str,
    /// Accuracy and speed. A model with no rating stays at the end, whichever way the order goes.
    pub meters: Option<(u8, u8)>,
    pub bytes: u64,
}

/// Puts `rows` in the order of `sort`. Rows with the same value go from the smallest download up.
pub fn arrange<T>(rows: &mut [T], sort: Sort, keys: impl Fn(&T) -> Keys<'_>) {
    rows.sort_by(|a, b| compare(&keys(a), &keys(b), sort));
}

fn compare(a: &Keys, b: &Keys, sort: Sort) -> Ordering {
    let turned = |order: Ordering| {
        if sort.rising { order } else { order.reverse() }
    };
    let rated = |a: Option<u8>, b: Option<u8>| match (a, b) {
        (Some(a), Some(b)) => turned(a.cmp(&b)),
        (a, b) => b.is_some().cmp(&a.is_some()),
    };
    let meter = |of: fn((u8, u8)) -> u8| rated(a.meters.map(of), b.meters.map(of));
    match sort.column {
        Column::Model => turned(a.name.to_lowercase().cmp(&b.name.to_lowercase())),
        Column::Accuracy => meter(|(accuracy, _)| accuracy),
        Column::Speed => meter(|(_, speed)| speed),
        Column::Size => turned(a.bytes.cmp(&b.bytes)),
    }
    .then(a.bytes.cmp(&b.bytes))
}

impl Models {
    pub fn sort(&self) -> Sort {
        self.storage
            .settings
            .get(SETTING)
            .and_then(|value| value.as_str().and_then(Sort::from_key))
            .unwrap_or_default()
    }

    /// A click on the name of `column`.
    pub fn sort_by(&mut self, column: Column, cx: &mut Context<Self>) {
        let key = self.sort().clicked(column).key();
        if let Err(error) = self
            .storage
            .settings
            .set_internal_later(SETTING, json!(key))
        {
            log::warn!("MODELS_SORT could not save {SETTING}: {error}");
        }
        hook::record_event("models", &format!("sort {key}"));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (&'static str, Option<(u8, u8)>, u64);

    const ROWS: [Row; 4] = [
        ("whisper base", Some((2, 10)), 60),
        ("Parakeet", Some((9, 9)), 416),
        ("Voice", None, 300),
        ("TinyASR", Some((9, 10)), 33),
    ];

    fn order(sort: Sort) -> Vec<&'static str> {
        let mut rows = ROWS;
        arrange(&mut rows, sort, |(name, meters, bytes)| Keys {
            name,
            meters: *meters,
            bytes: *bytes,
        });
        rows.map(|row| row.0).to_vec()
    }

    #[test]
    fn each_column_sorts_and_a_second_click_turns_it_around() {
        let model = Sort::default().clicked(Column::Model);
        assert_eq!(
            order(model),
            ["Parakeet", "TinyASR", "Voice", "whisper base"],
            "names in any case"
        );
        assert_eq!(
            order(model.clicked(Column::Model)),
            ["whisper base", "Voice", "TinyASR", "Parakeet"]
        );
        let size = Sort::default();
        assert_eq!(
            order(size),
            ["TinyASR", "whisper base", "Voice", "Parakeet"]
        );
        assert_eq!(
            order(size.clicked(Column::Size)),
            ["Parakeet", "Voice", "whisper base", "TinyASR"]
        );
    }

    #[test]
    fn ratings_start_with_the_best_and_a_model_without_one_stays_last() {
        let accuracy = Sort::default().clicked(Column::Accuracy);
        assert_eq!(
            order(accuracy),
            ["TinyASR", "Parakeet", "whisper base", "Voice"],
            "the smaller download leads between two alike"
        );
        assert_eq!(
            order(accuracy.clicked(Column::Accuracy)),
            ["whisper base", "TinyASR", "Parakeet", "Voice"]
        );
        assert_eq!(
            order(accuracy.clicked(Column::Speed)),
            ["TinyASR", "whisper base", "Parakeet", "Voice"]
        );
    }

    #[test]
    fn every_order_has_a_key_that_reads_back() {
        for column in Column::ALL {
            for rising in [true, false] {
                let sort = Sort { column, rising };
                assert_eq!(Sort::from_key(&sort.key()), Some(sort));
            }
        }
        for bad in ["", "size", "size-sideways", "color-up"] {
            assert_eq!(Sort::from_key(bad), None, "{bad}");
        }
    }
}
