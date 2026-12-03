//! Bounded ordered work shared by texture decoding and archive verification.
use crate::game_data::reader::Control;
use std::{
    io,
    sync::{Mutex, mpsc},
    thread,
    time::Duration,
};

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Texture,
    ArchiveHash,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Texture => "texture",
            Self::ArchiveHash => "inventory",
        }
    }
    fn wait_block(self) -> &'static str {
        match self {
            Self::Texture => "maps.wait_worker",
            Self::ArchiveHash => "inventory.wait_worker",
        }
    }
}
pub(super) fn count() -> usize {
    thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).clamp(1, 2))
}
fn forward(
    latest: &[Mutex<Option<crate::game_data::reader::Progress>>],
    previous: &mut Option<usize>,
    control: &mut Control<'_>,
) -> io::Result<()> {
    let mut updates: Vec<_> = latest
        .iter()
        .filter_map(|p| p.lock().unwrap().take())
        .collect();
    updates.sort_by_key(|p| p.completed);
    for p in updates {
        if previous.is_none_or(|last| p.completed > last) {
            control.emit(p.phase, p.completed, p.total, p.path.as_deref())?;
            *previous = Some(p.completed);
        }
    }
    Ok(())
}

pub(super) fn ordered<T: Sync, R: Send>(
    jobs: &[T],
    count: usize,
    kind: Kind,
    control: &mut Control<'_>,
    process: impl Fn(usize, &T, &mut Control<'_>) -> R + Sync,
    mut accept: impl FnMut(usize, R, &mut Control<'_>) -> io::Result<()>,
) -> io::Result<()> {
    if jobs.is_empty() {
        return Ok(());
    }
    let count = count.clamp(1, 2).min(jobs.len());
    let (cancel, ids, tracing) = control.worker_context();
    let latest: Vec<_> = (0..count).map(|_| Mutex::new(None)).collect();
    thread::scope(|scope| {
        let mut workers = Vec::new();
        for (slot, progress_slot) in latest.iter().enumerate() {
            let (send, receive) = mpsc::sync_channel::<usize>(0);
            let (result_send, result_receive) = mpsc::sync_channel(1);
            let process = &process;
            let ids = ids.clone();
            let handle = thread::Builder::new()
                .name(format!("{}-worker-{slot}", kind.name()))
                .spawn_scoped(scope, move || {
                    #[cfg(windows)]
                    {
                        use windows_sys::Win32::System::Threading::{
                            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
                            THREAD_PRIORITY_LOWEST,
                        };
                        // Bound CPU contention while leaving archive I/O schedulable.
                        unsafe {
                            SetThreadPriority(
                                GetCurrentThread(),
                                match kind {
                                    Kind::Texture => THREAD_PRIORITY_BELOW_NORMAL,
                                    Kind::ArchiveHash => THREAD_PRIORITY_LOWEST,
                                },
                            );
                        }
                    }
                    while let Ok(index) = receive.recv() {
                        let mut events = Vec::new();
                        let result = {
                            let mut timing = |e| events.push(e);
                            let mut progress = |p| {
                                if matches!(kind, Kind::ArchiveHash) {
                                    *progress_slot.lock().unwrap() = Some(p);
                                }
                            };
                            let mut worker =
                                Control::new(cancel, &mut progress).with_worker_ids(ids.clone());
                            if tracing {
                                worker = worker.with_timing(&mut timing);
                            }
                            process(slot, &jobs[index], &mut worker)
                        };
                        if result_send.send((result, events)).is_err() {
                            break;
                        }
                    }
                })?;
            workers.push((send, result_receive, handle));
        }
        let mut last_progress = None;
        let mut result = (|| {
            for batch in (0..jobs.len()).step_by(count) {
                control.check()?;
                let length = count.min(jobs.len() - batch);
                for (slot, (send, _, _)) in workers.iter().take(length).enumerate() {
                    send.send(batch + slot)
                        .map_err(|_| io::Error::other(format!("{} worker stopped", kind.name())))?;
                }
                // Merge in input order, regardless of completion order. This also
                // preserves allocation limits and duplicate/error precedence.
                for (slot, (_, receive, _)) in workers.iter().take(length).enumerate() {
                    let (result, events) =
                        control.measure(kind.wait_block(), None, 1, |control| {
                            loop {
                                control.check()?;
                                forward(&latest, &mut last_progress, control)?;
                                match receive.recv_timeout(Duration::from_millis(50)) {
                                    Ok(result) => break Ok(result),
                                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                                        break Err(io::Error::other(format!(
                                            "{} worker stopped",
                                            kind.name()
                                        )));
                                    }
                                }
                            }
                        })?;
                    forward(&latest, &mut last_progress, control)?;
                    for event in events {
                        control.relay(event);
                    }
                    control.check()?;
                    accept(batch + slot, result, control)?;
                }
            }
            Ok(())
        })();
        for (send, receive, handle) in workers {
            drop(send);
            drop(receive);
            if handle.join().is_err() {
                result = Err(io::Error::other(format!("{} worker panicked", kind.name())));
            }
        }
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Barrier,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    #[test]
    fn two_workers_overlap_but_results_and_span_ids_remain_ordered_and_unique() {
        let cancel = AtomicBool::new(false);
        let barrier = Barrier::new(2);
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let mut results = Vec::new();
        let mut events = Vec::new();
        let mut timing = |e| events.push(e);
        let mut progress = |_| {};
        let mut control = Control::new(&cancel, &mut progress).with_timing(&mut timing);
        ordered(
            &[0, 1, 2, 3, 4, 5],
            2,
            Kind::Texture,
            &mut control,
            |_, value, control| {
                control
                    .measure("test.texture", None, 1, |_| -> io::Result<usize> {
                        peak.fetch_max(active.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                        barrier.wait();
                        active.fetch_sub(1, Ordering::SeqCst);
                        Ok(*value)
                    })
                    .unwrap()
            },
            |index, value, _| {
                assert_eq!(index, value);
                results.push(value);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(peak.load(Ordering::SeqCst), 2);
        assert_eq!(results, [0, 1, 2, 3, 4, 5]);
        let ids = events
            .iter()
            .filter(|e| e.event == "block_started")
            .map(|e| e.span_id)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            ids.len(),
            events.iter().filter(|e| e.event == "block_started").count()
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| e.event == "block_started" && e.block == "test.texture")
                .count(),
            6
        );
        assert!(events.iter().all(|e| e.origin.is_some()));
    }

    #[test]
    fn cancellation_and_merge_errors_join_workers_without_scheduling_more_work() {
        for cancel_after_first in [true, false] {
            let cancel = AtomicBool::new(false);
            let started = AtomicUsize::new(0);
            let result = ordered(
                &[0, 1, 2, 3, 4, 5],
                2,
                Kind::Texture,
                &mut Control::new(&cancel, &mut |_| {}),
                |_, _, _| {
                    started.fetch_add(1, Ordering::SeqCst);
                },
                |_, _, _| {
                    if cancel_after_first {
                        cancel.store(true, Ordering::SeqCst);
                        Ok(())
                    } else {
                        Err(io::Error::other("merge failed"))
                    }
                },
            );
            assert!(result.is_err());
            assert_eq!(started.load(Ordering::SeqCst), 2);
        }
    }

    #[test]
    fn archive_progress_is_forwarded_before_workers_finish() {
        use crate::game_data::reader::Phase;
        use std::sync::Condvar;
        let cancel = AtomicBool::new(false);
        let gate = (Mutex::new(false), Condvar::new());
        let completed = AtomicUsize::new(0);
        let mut updates = 0;
        let caller = thread::current().id();
        ordered(
            &[0, 1],
            2,
            Kind::ArchiveHash,
            &mut Control::new(&cancel, &mut |_| {
                assert_eq!(thread::current().id(), caller);
                updates += 1;
                *gate.0.lock().unwrap() = true;
                gate.1.notify_all();
            }),
            |_, _, control| {
                let n = completed.fetch_add(1, Ordering::SeqCst) + 1;
                control
                    .emit(Phase::Inventory, n, 2, Some("archive"))
                    .unwrap();
                let (ready, timeout) = gate
                    .1
                    .wait_timeout_while(gate.0.lock().unwrap(), Duration::from_secs(2), |ready| {
                        !*ready
                    })
                    .unwrap();
                assert!(
                    *ready && !timeout.timed_out(),
                    "coordinator did not forward progress during work"
                );
            },
            |_, _, _| Ok(()),
        )
        .unwrap();
        assert!(updates > 0);
    }

    #[test]
    fn worker_panics_become_errors_and_do_not_escape_the_pool() {
        let cancel = AtomicBool::new(false);
        let result = ordered(
            &[0, 1],
            2,
            Kind::Texture,
            &mut Control::new(&cancel, &mut |_| {}),
            |_, value, _| {
                assert_ne!(*value, 0, "test worker panic");
            },
            |_, _, _| Ok(()),
        );
        assert!(result.unwrap_err().to_string().contains("panicked"));
    }
}
