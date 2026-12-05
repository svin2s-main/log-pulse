use std::collections::HashMap;

use serde::Serialize;

use crate::level::LogLevel;
use crate::normalizer::normalize;

/// Aggregated statistics for a single normalized log template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogEntry {
    pub template: String,
    pub level: LogLevel,
    pub count: u64,
    pub first_sample: String,
    pub last_sample: String,
}

/// Deduplicates and counts log lines by their normalized template,
/// preserving first-seen order.
#[derive(Debug, Default)]
pub struct LogAggregator {
    entries: Vec<LogEntry>,
    index_by_template: HashMap<String, usize>,
    total_lines: u64,
}

impl LogAggregator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Normalizes `line` and updates the aggregated entry for its template.
    #[cfg(test)]
    pub fn push(&mut self, line: &str) {
        self.push_with_level(line, crate::level::detect_level(line));
    }

    /// Normalizes `line` with a pre-detected `level` and updates the aggregated entry.
    pub fn push_with_level(&mut self, line: &str, level: LogLevel) {
        self.total_lines += 1;
        let template = normalize(line);

        if let Some(&idx) = self.index_by_template.get(&template) {
            let entry = &mut self.entries[idx];
            entry.count += 1;
            entry.last_sample = line.to_string();
        } else {
            let idx = self.entries.len();
            self.index_by_template.insert(template.clone(), idx);
            self.entries.push(LogEntry {
                template,
                level,
                count: 1,
                first_sample: line.to_string(),
                last_sample: line.to_string(),
            });
        }
    }

    pub fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    pub fn total_lines(&self) -> u64 {
        self.total_lines
    }

    pub fn unique_count(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::LogAggregator;

    #[test]
    fn groups_similar_lines_and_preserves_order() {
        let mut agg = LogAggregator::new();
        agg.push("2026-12-03T10:00:01Z User 101 logged in from 10.0.0.1");
        agg.push("2026-12-03T10:00:02Z Cache miss for key 42");
        agg.push("2026-12-03T10:00:03Z User 202 logged in from 10.0.0.2");

        assert_eq!(agg.total_lines(), 3);
        assert_eq!(agg.unique_count(), 2);

        let entries = agg.entries();
        assert_eq!(entries[0].template, "<TS> User <NUM> logged in from <IP>");
        assert_eq!(entries[0].count, 2);
        assert_eq!(
            entries[0].first_sample,
            "2026-12-03T10:00:01Z User 101 logged in from 10.0.0.1"
        );
        assert_eq!(
            entries[0].last_sample,
            "2026-12-03T10:00:03Z User 202 logged in from 10.0.0.2"
        );

        assert_eq!(entries[1].template, "<TS> Cache miss for key <NUM>");
        assert_eq!(entries[1].count, 1);
    }

    #[test]
    fn empty_aggregator_has_zero_counts() {
        let agg = LogAggregator::new();
        assert_eq!(agg.total_lines(), 0);
        assert_eq!(agg.unique_count(), 0);
        assert!(agg.entries().is_empty());
    }
}
