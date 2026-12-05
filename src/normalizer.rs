use std::borrow::Cow;
use std::sync::OnceLock;

use regex::Regex;

struct Patterns {
    timestamp: Regex,
    uuid: Regex,
    ipv4: Regex,
    number: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| Patterns {
        // Order matters: timestamps, UUIDs, and IPv4s contain digits and must
        // be replaced before standalone numbers.
        timestamp: Regex::new(
            r"\b\d{4}-\d{2}-\d{2}(?:[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?)?\b",
        )
        .expect("valid timestamp regex"),
        uuid: Regex::new(
            r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b",
        )
        .expect("valid uuid regex"),
        ipv4: Regex::new(
            r"\b(?:(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\.){3}(?:25[0-5]|2[0-4]\d|[01]?\d\d?)\b",
        )
        .expect("valid ipv4 regex"),
        number: Regex::new(r"\b\d+\b").expect("valid number regex"),
    })
}

/// Normalizes a log line by replacing dynamic fragments (timestamps, UUIDs,
/// IPv4 addresses, and numbers) with placeholders.
pub fn normalize(line: &str) -> String {
    let p = patterns();

    let s: Cow<'_, str> = p.timestamp.replace_all(line, "<TS>");
    let s: Cow<'_, str> = Cow::Owned(p.uuid.replace_all(&s, "<UUID>").into_owned());
    let s: Cow<'_, str> = Cow::Owned(p.ipv4.replace_all(&s, "<IP>").into_owned());
    p.number.replace_all(&s, "<NUM>").into_owned()
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn replaces_uuid() {
        let line = "Request 550e8400-e29b-41d4-a716-446655440000 failed";
        assert_eq!(normalize(line), "Request <UUID> failed");
    }

    #[test]
    fn replaces_uppercase_uuid() {
        let line = "id=550E8400-E29B-41D4-A716-446655440000";
        assert_eq!(normalize(line), "id=<UUID>");
    }

    #[test]
    fn replaces_ipv4_and_port() {
        let line = "Connected to 192.168.1.42:8080 from 10.0.0.1";
        assert_eq!(normalize(line), "Connected to <IP>:<NUM> from <IP>");
    }

    #[test]
    fn replaces_iso_timestamps() {
        let line = "2026-12-03T19:02:49.123Z INFO started";
        assert_eq!(normalize(line), "<TS> INFO started");

        let line_offset = "2026-12-03 19:02:49+02:00 WARN retry";
        assert_eq!(normalize(line_offset), "<TS> WARN retry");

        let date_only = "date=2026-12-03 ok";
        assert_eq!(normalize(date_only), "date=<TS> ok");
    }

    #[test]
    fn replaces_numbers() {
        let line = "Processed 42 items in 150 ms for user 9912";
        assert_eq!(
            normalize(line),
            "Processed <NUM> items in <NUM> ms for user <NUM>"
        );
    }

    #[test]
    fn replaces_combined_fragments_in_correct_order() {
        let line = "2026-12-03T10:15:30Z [req=550e8400-e29b-41d4-a716-446655440000] client=172.16.0.5 status=200 latency=14ms";
        assert_eq!(
            normalize(line),
            "<TS> [req=<UUID>] client=<IP> status=<NUM> latency=14ms"
        );
    }
}
