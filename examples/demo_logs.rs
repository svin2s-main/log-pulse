use std::io::{self, Write};
use std::thread;
use std::time::Duration;

fn main() {
    let stdout = io::stdout();
    let mut out = stdout.lock();

    for i in 1..=25 {
        let sec = 10 + (i % 50);
        let ip_last = 10 + (i % 15);
        let user_id = 1000 + i * 7;

        let line = match i % 5 {
            0 => format!(
                "2026-12-03T19:15:{sec:02}Z ERROR [req=550e8400-e29b-41d4-a716-44665544{i:04}] Database connection timeout for user {user_id} from 10.0.1.{ip_last}"
            ),
            1 | 2 => format!(
                "2026-12-03T19:15:{sec:02}Z INFO Request 550e8400-e29b-41d4-a716-44665544{i:04} completed in {} ms for user {user_id}",
                12 + (i % 30)
            ),
            3 => format!(
                "2026-12-03T19:15:{sec:02}Z WARN High memory usage: {}% on worker-{i}",
                78 + (i % 18)
            ),
            _ => format!(
                "2026-12-03T19:15:{sec:02}Z DEBUG Cache hit for session 192.168.1.{ip_last}:8080"
            ),
        };

        if writeln!(out, "{line}").is_err() {
            break;
        }
        let _ = out.flush();
        thread::sleep(Duration::from_millis(60));
    }
}
