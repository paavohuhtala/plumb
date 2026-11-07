//! `plumb game run --profile`: the load profile's timeline as a table
//! (`docs/research/load-times.md`).

use serde_json::Value;

/// Prints the profile's timeline: each change of game state and lot mode, with the time since the
/// process started and the main thread's CPU time and file reads since the previous change.
pub(super) fn print_phases(report: &Value) {
    for line in phase_table(report) {
        println!("{line}");
    }
}

/// The lines [`print_phases`] prints: a header and a row per change, or nothing without a
/// timeline.
fn phase_table(report: &Value) -> Vec<String> {
    let Some(timeline) = report["timeline"].as_array() else {
        return Vec::new();
    };
    let number = |v: &Value| v.as_u64().unwrap_or(0) as f64;
    let mut previous: Option<&Value> = None;
    let mut lines = vec![format!(
        "{:>8} {:>8} {:>8} {:>9} {:>8} {:>6}  screen",
        "at s", "wall s", "main cpu", "read MB", "read s", "sys %"
    )];
    // Entries recorded on other threads (the report, timer requests) have no main-thread CPU time.
    for entry in timeline.iter().filter(|e| e["main_cpu_us"].is_u64()) {
        let t = number(&entry["t_us"]) / 1e6;
        let system = previous.map_or(0.0, |p| {
            let busy = number(&entry["system_busy_us"]) - number(&p["system_busy_us"]);
            let total = number(&entry["system_total_us"]) - number(&p["system_total_us"]);
            if total > 0.0 { 100.0 * busy / total } else { 0.0 }
        });
        let (wall, cpu, mb, read) = match previous {
            Some(p) => (
                t - number(&p["t_us"]) / 1e6,
                (number(&entry["main_cpu_us"]) - number(&p["main_cpu_us"])) / 1e6,
                (number(&entry["counters"]["main"]["read_bytes"]) + number(&entry["counters"]["other"]["read_bytes"])
                    - number(&p["counters"]["main"]["read_bytes"])
                    - number(&p["counters"]["other"]["read_bytes"]))
                    / 1e6,
                (number(&entry["counters"]["main"]["read_ns"]) - number(&p["counters"]["main"]["read_ns"])) / 1e9,
            ),
            None => (t, number(&entry["main_cpu_us"]) / 1e6, 0.0, 0.0),
        };
        let screen = match (entry["state"].as_u64(), entry["lot_mode"].as_u64()) {
            (Some(state), Some(mode)) => format!("{state:#010x} mode {mode}"),
            (Some(state), None) => format!("{state:#010x}"),
            _ => entry["event"].as_str().unwrap_or("").to_owned(),
        };
        lines.push(format!(
            "{t:>8.2} {wall:>8.2} {cpu:>8.2} {mb:>9.1} {read:>8.2} {system:>6.0}  {screen}"
        ));
        previous = Some(entry);
    }
    lines
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn phases_are_differences_between_main_thread_entries() {
        assert!(phase_table(&json!({})).is_empty());
        let report = json!({ "timeline": [
            { "t_us": 1_000_000, "main_cpu_us": 500_000, "event": "start",
              "system_busy_us": 0, "system_total_us": 0 },
            { "t_us": 1_500_000, "event": "timer" },
            { "t_us": 3_000_000, "main_cpu_us": 1_500_000, "state": 0xabea_28c7u32,
              "system_busy_us": 500, "system_total_us": 1000,
              "counters": { "main": { "read_bytes": 2_000_000, "read_ns": 250_000_000 },
                            "other": { "read_bytes": 500_000 } } },
            { "t_us": 4_000_000, "main_cpu_us": 1_600_000, "state": 0x0bea_28c2u32, "lot_mode": 2,
              "system_busy_us": 500, "system_total_us": 1000,
              "counters": { "main": { "read_bytes": 2_000_000, "read_ns": 250_000_000 },
                            "other": { "read_bytes": 500_000 } } },
        ]});
        let lines = phase_table(&report);
        assert_eq!(lines.len(), 4, "{lines:#?}");
        assert!(lines[0].ends_with("  screen"));
        assert_eq!(lines[1], "    1.00     1.00     0.50       0.0     0.00      0  start");
        assert_eq!(
            lines[2],
            "    3.00     2.00     1.00       2.5     0.25     50  0xabea28c7"
        );
        assert_eq!(
            lines[3],
            "    4.00     1.00     0.10       0.0     0.00      0  0x0bea28c2 mode 2"
        );
    }
}
