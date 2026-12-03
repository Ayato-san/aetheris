//! Buffered per-run profiling, independent of UI refresh and disposable inputs.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Clone, Serialize)]
pub(super) struct Event {
    pub event: &'static str,
    pub span_id: u64,
    pub parent_span_id: Option<u64>,
    pub block: String,
    pub resource: Option<String>,
    pub units: u64,
    pub duration_us: Option<u64>,
    pub self_duration_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_cpu_us: Option<u64>,
    pub success: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    #[serde(skip)]
    pub origin: Option<Origin>,
}

#[derive(Clone)]
pub(super) struct Origin {
    timestamp: String,
    thread_id: String,
    thread_name: Option<String>,
}
impl Origin {
    pub fn now() -> Self {
        Self {
            timestamp: timestamp(),
            thread_id: format!("{:?}", std::thread::current().id()),
            thread_name: std::thread::current().name().map(str::to_owned),
        }
    }
}

/// CPU used by this thread only. Unlike elapsed time it excludes disk waits
/// and scheduler throttling, and does not include work delegated to other threads.
pub(super) fn thread_cpu_us() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::FILETIME,
            System::Threading::{GetCurrentThread, GetThreadTimes},
        };
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // All output pointers refer to initialized local FILETIME values.
        if unsafe {
            GetThreadTimes(
                GetCurrentThread(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } == 0
        {
            return None;
        }
        let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
        Some(ticks(kernel).saturating_add(ticks(user)) / 10)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Aggregate {
    block: String,
    calls: u64,
    units: u64,
    failures: u64,
    total_us: u64,
    self_us: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thread_cpu_us: Option<u64>,
    max_us: u64,
    slowest_resource: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct Summary {
    format: u32,
    run: String,
    started_at: String,
    updated_at: String,
    status: String,
    wall_time_notice: String,
    blocks_by_self_time: Vec<Aggregate>,
    #[serde(default)]
    metrics: BTreeMap<String, serde_json::Value>,
}

pub(super) struct Journal {
    writer: BufWriter<fs::File>,
    summary_path: PathBuf,
    summary: Summary,
    blocks: BTreeMap<String, Aggregate>,
    last_flush: Instant,
    error: Option<io::Error>,
}

fn timestamp() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .expect("UTC timestamp is representable")
}

impl Journal {
    pub fn path(directory: &Path, run: &str) -> PathBuf {
        directory.join(format!("extraction-{run}.jsonl"))
    }
    pub fn open(directory: &Path, run: &str, append: bool) -> io::Result<Self> {
        if run.len() != 32 || !run.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(io::Error::other("invalid profiling run identity"));
        }
        fs::create_dir_all(directory)?;
        let summary_path = directory.join(format!("extraction-{run}.summary.json"));
        let now = timestamp();
        let mut summary = if append && summary_path.is_file() {
            if fs::metadata(&summary_path)?.len() > 1024 * 1024 {
                return Err(io::Error::other("profiling summary exceeds limit"));
            }
            let summary: Summary = serde_json::from_slice(&fs::read(&summary_path)?)?;
            if summary.format != 1 || summary.run != run {
                return Err(io::Error::other("profiling summary identity mismatch"));
            }
            summary
        } else {
            Summary { format: 1, run: run.into(), started_at: now.clone(), updated_at: now, status: "running".into(), wall_time_notice: "Wall-clock microseconds, including I/O, waiting and priority throttling. total_us includes children; self_us excludes measured children. Units depend on block (rows/files/bytes); calls count work blocks. Worker durations can overlap coordinator wall time and each other; do not sum them as elapsed time. Relayed events retain their producing thread and timestamp. Parallel speedup cannot be inferred from duration alone.".into(), blocks_by_self_time: vec![], metrics: BTreeMap::new() }
        };
        let blocks = std::mem::take(&mut summary.blocks_by_self_time)
            .into_iter()
            .map(|b| (b.block.clone(), b))
            .collect();
        let writer = BufWriter::with_capacity(
            64 * 1024,
            fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(append)
                .truncate(!append)
                .open(Self::path(directory, run))?,
        );
        let mut journal = Self {
            writer,
            summary_path,
            summary,
            blocks,
            last_flush: Instant::now(),
            error: None,
        };
        journal.marker("session_started", "running")?;
        journal.writer.flush()?;
        Ok(journal)
    }

    fn marker(&mut self, event: &str, status: &str) -> io::Result<()> {
        serde_json::to_writer(
            &mut self.writer,
            &serde_json::json!({"timestamp":timestamp(),"run":self.summary.run,"event":event,"status":status,"thread_id":format!("{:?}",std::thread::current().id())}),
        )?;
        self.writer.write_all(b"\n")
    }

    pub fn record(&mut self, event: Event) {
        if self.error.is_some() {
            return;
        }
        if let Some(details) = &event.details {
            self.summary
                .metrics
                .insert(event.block.clone(), details.clone());
        }
        if let Some(duration) = event.duration_us {
            let b = self
                .blocks
                .entry(event.block.clone())
                .or_insert_with(|| Aggregate {
                    block: event.block.clone(),
                    ..Aggregate::default()
                });
            if let Some(cpu) = event.thread_cpu_us {
                b.thread_cpu_us = Some(b.thread_cpu_us.unwrap_or(0).saturating_add(cpu));
            }
            b.calls += 1;
            b.units = b.units.saturating_add(event.units);
            b.failures += u64::from(event.success == Some(false));
            b.total_us = b.total_us.saturating_add(duration);
            b.self_us = b
                .self_us
                .saturating_add(event.self_duration_us.unwrap_or(duration));
            if duration >= b.max_us {
                b.max_us = duration;
                b.slowest_resource = event.resource.clone();
            }
        }
        // Make a long SQLite/whole-stage operation visible before it starts,
        // while keeping the thousands of per-file events buffered.
        let stage_started = event.event == "block_metrics"
            || event.event == "block_started"
                && (event.resource.is_none() || event.block == "catalogue.foreign_keys_table");
        let result = (|| -> io::Result<()> {
            let origin = event.origin.clone().unwrap_or_else(Origin::now);
            serde_json::to_writer(
                &mut self.writer,
                &serde_json::json!({"timestamp":origin.timestamp,"run":self.summary.run,"thread_id":origin.thread_id,"thread_name":origin.thread_name,"work":event}),
            )?;
            self.writer.write_all(b"\n")?;
            if stage_started || self.last_flush.elapsed() >= Duration::from_secs(1) {
                self.writer.flush()?;
                self.last_flush = Instant::now();
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.error = Some(error);
        }
    }

    pub fn finish(mut self, status: &str) -> io::Result<()> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        self.marker("session_finished", status)?;
        self.writer.flush()?;
        self.summary.updated_at = timestamp();
        self.summary.status = status.into();
        self.summary.blocks_by_self_time = self.blocks.into_values().collect();
        self.summary.blocks_by_self_time.sort_by(|a, b| {
            b.self_us
                .cmp(&a.self_us)
                .then_with(|| a.block.cmp(&b.block))
        });
        crate::engine_ini::storage::atomic_replace(
            &self.summary_path,
            &serde_json::to_vec_pretty(&self.summary)?,
            None,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_data::reader::Control;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn relayed_events_keep_the_original_thread_and_timestamp() {
        let root = root();
        let run = "b".repeat(32);
        let origin = std::thread::Builder::new()
            .name("test-texture-worker".into())
            .spawn(Origin::now)
            .unwrap()
            .join()
            .unwrap();
        let expected_timestamp = origin.timestamp.clone();
        let mut journal = Journal::open(&root, &run, false).unwrap();
        journal.record(Event {
            event: "block_finished",
            span_id: 1,
            parent_span_id: None,
            block: "texture.encode_png".into(),
            resource: None,
            units: 1,
            duration_us: Some(12),
            self_duration_us: Some(12),
            thread_cpu_us: Some(7),
            success: Some(true),
            details: None,
            origin: Some(origin),
        });
        journal.finish("complete").unwrap();
        let log = fs::read_to_string(Journal::path(&root, &run)).unwrap();
        let event: serde_json::Value = serde_json::from_str(log.lines().nth(1).unwrap()).unwrap();
        assert_eq!(event["thread_name"], "test-texture-worker");
        assert_eq!(event["timestamp"], expected_timestamp);
        assert_eq!(event["work"]["thread_cpu_us"], 7);
        let summary: Summary = serde_json::from_slice(
            &fs::read(root.join(format!("extraction-{run}.summary.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(summary.blocks_by_self_time[0].thread_cpu_us, Some(7));
        fs::remove_dir_all(root).unwrap();
    }

    fn root() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "aetheris-timing-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn nested_work_retains_parent_failure_and_self_time() {
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let mut callback = |event| events.push(event);
        let mut progress = |_| {};
        let result = Control::new(&cancel, &mut progress)
            .with_timing(&mut callback)
            .measure("parent", None, 1, |control| {
                control.measure("child", Some("file.bin"), 7, |_| {
                    Err::<(), _>(io::Error::other("fixture"))
                })
            });
        assert!(result.is_err());
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].event, "block_started");
        assert_eq!(events[1].parent_span_id, Some(events[0].span_id));
        assert_eq!(events[2].units, 7);
        assert_eq!(events[2].success, Some(false));
        assert_eq!(events[3].success, Some(false));
        assert_eq!(
            events[3].duration_us.unwrap(),
            events[3].self_duration_us.unwrap() + events[2].duration_us.unwrap()
        );
    }

    #[test]
    fn inventory_profiling_separates_reads_from_hashing_without_changing_digest() {
        let root = root();
        let bytes = vec![0x5a; 512 * 1024 + 17];
        fs::write(root.join("sample.ucas"), &bytes).unwrap();
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let archives = crate::game_data::inspect_with_control(
            &root,
            &mut Control::new(&cancel, &mut |_| {}).with_timing(&mut |event| events.push(event)),
        )
        .unwrap();
        use sha2::{Digest, Sha256};
        assert_eq!(archives[0].sha256, hex::encode(Sha256::digest(&bytes)));
        let parent = events.iter().find(|e| e.event == "block_finished").unwrap();
        let mut child_us = 0;
        for block in ["inventory.read_bytes", "inventory.sha256_bytes"] {
            let child = events.iter().find(|e| e.block == block).unwrap();
            assert_eq!(child.parent_span_id, Some(parent.span_id));
            assert_eq!(child.units, bytes.len() as u64);
            assert_eq!(child.success, Some(true));
            child_us += child.duration_us.unwrap();
        }
        assert_eq!(
            parent.duration_us.unwrap(),
            parent.self_duration_us.unwrap() + child_us
        );
        #[cfg(windows)]
        assert!(parent.thread_cpu_us.is_some());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn journal_survives_workspace_cleanup_and_appends_publication() {
        let root = root();
        let workspace = root.join("game-data");
        fs::create_dir(&workspace).unwrap();
        let dir = root.join("logs/game-data");
        let run = "a".repeat(32);
        let event = |name: &str, total, self_us| Event {
            event: "block_finished",
            span_id: 1,
            parent_span_id: None,
            block: name.into(),
            resource: Some("asset".into()),
            units: 2,
            duration_us: Some(total),
            self_duration_us: Some(self_us),
            thread_cpu_us: Some(10),
            success: Some(true),
            details: None,
            origin: None,
        };
        let mut journal = Journal::open(&dir, &run, false).unwrap();
        journal.record(Event {
            event: "block_started",
            resource: None,
            duration_us: None,
            self_duration_us: None,
            success: None,
            ..event("local.build", 100, 20)
        });
        assert!(
            fs::read_to_string(Journal::path(&dir, &run))
                .unwrap()
                .contains("block_started")
        );
        journal.record(event("local.build", 100, 20));
        journal.record(Event {
            event: "block_metrics",
            duration_us: None,
            self_duration_us: None,
            details: Some(serde_json::json!({"performed":false,"reclaimed_bytes":0})),
            ..event("catalogue.compaction", 0, 0)
        });
        journal.finish("built").unwrap();
        fs::remove_dir_all(&workspace).unwrap();
        let mut journal = Journal::open(&dir, &run, true).unwrap();
        journal.record(event("local.publish", 50, 50));
        journal.finish("complete").unwrap();
        let summary: Summary = serde_json::from_slice(
            &fs::read(dir.join(format!("extraction-{run}.summary.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(summary.status, "complete");
        assert_eq!(summary.metrics["catalogue.compaction"]["performed"], false);
        assert!(summary.started_at.ends_with('Z'));
        assert_eq!(summary.blocks_by_self_time.len(), 2);
        assert_eq!(summary.blocks_by_self_time[0].block, "local.publish");
        assert_eq!(summary.blocks_by_self_time[0].thread_cpu_us, Some(10));
        assert_eq!(summary.blocks_by_self_time[1].thread_cpu_us, Some(10));
        let lines = fs::read_to_string(Journal::path(&dir, &run)).unwrap();
        let rows = lines
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 8);
        assert!(
            rows.iter()
                .all(|r| r["timestamp"].as_str().unwrap().ends_with('Z'))
        );
        assert_eq!(
            rows.iter()
                .filter(|r| r["event"] == "session_started")
                .count(),
            2
        );
        assert!(Journal::open(&dir, "../outside", false).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
