//! Shared archive/protection workflow for maintainers and the future UI worker.
//! This prepares decoded inputs; it neither validates schemas nor activates a DB.
use super::{archives, assets, binary::invalid};
use serde::Serialize;
use std::{
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Inventory,
    Publish,
    Mount,
    Extract,
    Images,
    KeySearch,
    Decrypt,
    Decode,
    Normalize,
    Download,
    Complete,
}
#[derive(Clone, Debug, Serialize)]
pub struct Progress {
    pub phase: Phase,
    pub completed: usize,
    pub total: usize,
    pub path: Option<String>,
}
/// One control object per invocation. Callbacks run on the caller's worker;
/// there is no global key, mutable session or dependency on an UI executor.
pub struct Control<'a> {
    cancel: &'a AtomicBool,
    progress: &'a mut dyn FnMut(Progress),
    timing: Option<&'a mut dyn FnMut(super::timing::Event)>,
    span: Option<u64>,
    next_span: Arc<AtomicU64>,
    children_us: u64,
}
impl<'a> Control<'a> {
    pub fn new(cancel: &'a AtomicBool, progress: &'a mut dyn FnMut(Progress)) -> Self {
        Self {
            cancel,
            progress,
            timing: None,
            span: None,
            next_span: Arc::new(AtomicU64::new(0)),
            children_us: 0,
        }
    }
    pub(super) fn with_timing(mut self, timing: &'a mut dyn FnMut(super::timing::Event)) -> Self {
        self.timing = Some(timing);
        self
    }
    pub(super) fn worker_context(&self) -> (&'a AtomicBool, Arc<AtomicU64>, bool) {
        (self.cancel, self.next_span.clone(), self.timing.is_some())
    }
    pub(super) fn with_worker_ids(mut self, ids: Arc<AtomicU64>) -> Self {
        self.next_span = ids;
        self
    }
    pub(super) fn relay(&mut self, event: super::timing::Event) {
        if let Some(timing) = self.timing.as_mut() {
            timing(event);
        }
    }
    /// Aggregate interleaved archive block operations without emitting an event
    /// for every compression block (which would create enormous image logs).
    pub(super) fn accumulated(
        &mut self,
        block: &'static str,
        resource: &str,
        units: u64,
        elapsed: std::time::Duration,
    ) {
        if self.timing.is_none() {
            return;
        }
        let duration = elapsed.as_micros().min(u128::from(u64::MAX)) as u64;
        self.children_us = self.children_us.saturating_add(duration);
        let id = self.next_span.fetch_add(1, Ordering::Relaxed) + 1;
        self.relay(super::timing::Event {
            event: "block_accumulated",
            span_id: id,
            parent_span_id: self.span,
            block: block.into(),
            resource: Some(resource.into()),
            units,
            duration_us: Some(duration),
            self_duration_us: Some(duration),
            thread_cpu_us: None,
            success: Some(true),
            details: None,
            origin: Some(super::timing::Origin::now()),
        });
    }
    /// Inclusive wall time and self time are distinct, so nested work can be
    /// ranked without counting child operations twice. Units are caller-defined
    /// rows, files or bytes, documented by the block name.
    pub(super) fn measure<T, E>(
        &mut self,
        block: &'static str,
        resource: Option<&str>,
        units: u64,
        work: impl FnOnce(&mut Self) -> Result<T, E>,
    ) -> Result<T, E> {
        if self.timing.is_none() {
            return work(self);
        }
        let id = self.next_span.fetch_add(1, Ordering::Relaxed) + 1;
        let parent = self.span.replace(id);
        let previous_children = std::mem::take(&mut self.children_us);
        let started = std::time::Instant::now();
        let cpu_started = super::timing::thread_cpu_us();
        let event = super::timing::Event {
            event: "block_started",
            span_id: id,
            parent_span_id: parent,
            block: block.into(),
            resource: resource.map(str::to_owned),
            units,
            duration_us: None,
            self_duration_us: None,
            thread_cpu_us: None,
            success: None,
            details: None,
            origin: Some(super::timing::Origin::now()),
        };
        (self.timing.as_mut().unwrap())(event.clone());
        let result = work(self);
        let cpu_us = cpu_started
            .zip(super::timing::thread_cpu_us())
            .map(|(before, after)| after.saturating_sub(before));
        let duration_us = started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        let self_us = duration_us.saturating_sub(self.children_us);
        self.children_us = previous_children.saturating_add(duration_us);
        self.span = parent;
        (self.timing.as_mut().unwrap())(super::timing::Event {
            event: "block_finished",
            duration_us: Some(duration_us),
            self_duration_us: Some(self_us),
            thread_cpu_us: cpu_us,
            success: Some(result.is_ok()),
            origin: Some(super::timing::Origin::now()),
            ..event
        });
        result
    }
    pub(super) fn metrics(&mut self, block: &'static str, details: serde_json::Value) {
        if let Some(timing) = self.timing.as_mut() {
            let id = self.next_span.fetch_add(1, Ordering::Relaxed) + 1;
            timing(super::timing::Event {
                event: "block_metrics",
                span_id: id,
                parent_span_id: self.span,
                block: block.into(),
                resource: None,
                units: 0,
                duration_us: None,
                self_duration_us: None,
                thread_cpu_us: None,
                success: None,
                details: Some(details),
                origin: Some(super::timing::Origin::now()),
            });
        }
    }
    pub fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "client reading cancelled",
            ))
        } else {
            Ok(())
        }
    }
    pub(super) fn emit(
        &mut self,
        phase: Phase,
        completed: usize,
        total: usize,
        path: Option<&str>,
    ) -> io::Result<()> {
        self.check()?;
        (self.progress)(Progress {
            phase,
            completed,
            total,
            path: path.map(str::to_owned),
        });
        self.check()
    }
}
#[derive(Serialize)]
pub struct Report {
    pub state: &'static str,
    pub extracted: usize,
    pub decoded: usize,
    pub app_version: Option<String>,
    pub errors: Vec<String>,
}
fn write(output: &Path, report: &Report) -> io::Result<()> {
    crate::engine_ini::storage::atomic_replace(
        &output.join("reader.json"),
        &serde_json::to_vec_pretty(report)?,
        None,
    )
}
/// A fresh work directory keeps failed or cancelled attempts separate from any
/// prior result. Archive AES and manifest material are deliberately independent.
pub fn read_client(
    paks: &Path,
    archive_key: [u8; 32],
    manifest_material: &[u8; 32],
    output: &Path,
    control: &mut Control<'_>,
) -> io::Result<Report> {
    control.check()?;
    let paks = paks.canonicalize()?;
    if output
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(invalid("output path must not contain parent traversal"));
    }
    if output.exists() {
        return Err(invalid("client reading requires a fresh work directory"));
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize()?;
    if parent.starts_with(&paks) {
        return Err(invalid(
            "client reading output must be outside the archive directory",
        ));
    }
    fs::create_dir(output)?;
    let output = output.canonicalize()?;
    let mut report = Report {
        state: "incomplete",
        extracted: 0,
        decoded: 0,
        app_version: None,
        errors: vec![],
    };
    write(&output, &report)?;
    let result = (|| -> io::Result<()> {
        let extracted = control.measure("archives.read", None, 1, |control| {
            archives::extract_data_with_control(&paks, &output.join("raw"), archive_key, control)
        })?;
        report.extracted = extracted.files.len();
        if !extracted.errors.is_empty() {
            report.errors = extracted.errors;
            report.state = "partial";
            return Ok(());
        }
        let decoded = control.measure("assets.decrypt", None, 1, |control| {
            assets::decrypt_extraction_with_control(
                &output.join("raw"),
                manifest_material,
                &output.join("decoded"),
                control,
            )
        })?;
        report.decoded = decoded.files.len();
        report.app_version = decoded.app_version;
        report.errors = decoded.errors;
        report.state = if report.errors.is_empty() {
            "complete"
        } else {
            "partial"
        };
        control.emit(Phase::Complete, 1, 1, None)
    })();
    if let Err(error) = result {
        report.state = if error.kind() == io::ErrorKind::Interrupted {
            "cancelled"
        } else {
            "failed"
        };
        report.errors.push(error.to_string());
        write(&output, &report)?;
        return Err(error);
    }
    write(&output, &report)?;
    Ok(report)
}
