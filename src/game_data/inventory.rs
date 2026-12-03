//! Complete SHA-256 inventories, with at most two bounded file readers.
use super::{
    Archive,
    reader::{Control, Phase},
    workers,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime},
};

const BUFFER_BYTES: usize = 256 * 1024;
struct Job {
    path: PathBuf,
    components: Vec<String>,
    size: u64,
    index: usize,
}
struct Verified {
    archive: Archive,
    modified: SystemTime,
}

pub(super) fn inspect(
    root: &Path,
    worker_count: Option<usize>,
    control: &mut Control<'_>,
) -> io::Result<Vec<Archive>> {
    control.check()?;
    if !fs::symlink_metadata(root)?.file_type().is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "client path is not a directory",
        ));
    }
    let mut paths = Vec::new();
    super::visit(root, root, &mut paths)?;
    paths.sort();
    if paths.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no pak, utoc, or ucas files found",
        ));
    }
    let mut total = 0u64;
    let mut jobs = Vec::with_capacity(paths.len());
    for (index, (path, components)) in paths.into_iter().enumerate() {
        control.check()?;
        let size = fs::metadata(&path)?.len();
        total = total
            .checked_add(size)
            .ok_or_else(|| io::Error::other("archive size overflow"))?;
        jobs.push(Job {
            path,
            components,
            size,
            index,
        });
    }
    // Pair similarly sized jobs to limit idle time in the bounded ordered pool.
    jobs.sort_by_key(|j| std::cmp::Reverse(j.size));
    let count = worker_count
        .unwrap_or_else(workers::count)
        .clamp(1, 2)
        .min(jobs.len());
    control.metrics("inventory.workers", serde_json::json!({"workers":count,"files":jobs.len(),"bytes":total,"in_flight_files":count,"buffer_bytes_per_worker":BUFFER_BYTES,"schedule":"largest_first","cpu_policy":"lowest_on_windows","io_policy":"inherited"}));
    let completed = AtomicU64::new(0);
    let mut results = Vec::with_capacity(jobs.len());
    if count == 1 {
        for job in &jobs {
            results.push((job.index, hash_file(job, &completed, total, control)?));
        }
    } else {
        workers::ordered(
            &jobs,
            count,
            workers::Kind::ArchiveHash,
            control,
            |_, job, control| hash_file(job, &completed, total, control),
            |position, result, _| {
                results.push((jobs[position].index, result?));
                Ok(())
            },
        )?;
    }
    results.sort_by_key(|(index, _)| *index);
    control.measure(
        "inventory.verify_metadata",
        None,
        results.len() as u64,
        |control| {
            for (_, verified) in &results {
                control.check()?;
                let path = verified
                    .archive
                    .path
                    .iter()
                    .fold(root.to_path_buf(), |p, c| p.join(c));
                verify(
                    &fs::symlink_metadata(path)?,
                    verified.archive.size,
                    verified.modified,
                )?;
            }
            Ok::<_, io::Error>(())
        },
    )?;
    Ok(results.into_iter().map(|(_, v)| v.archive).collect())
}
fn verify(metadata: &fs::Metadata, size: u64, modified: SystemTime) -> io::Result<()> {
    if !metadata.is_file() || metadata.len() != size || metadata.modified()? != modified {
        return Err(io::Error::other("archive changed during inspection"));
    }
    Ok(())
}
fn hash_file(
    job: &Job,
    completed: &AtomicU64,
    total: u64,
    control: &mut Control<'_>,
) -> io::Result<Verified> {
    let resource = job.components.join("/");
    control.measure(
        "inventory.hash_bytes",
        Some(&resource),
        job.size,
        |control| {
            control.check()?;
            let initial = fs::symlink_metadata(&job.path)?;
            if !initial.is_file() {
                return Err(io::Error::other("archive replaced before inspection"));
            }
            let mut file = fs::File::open(&job.path)?;
            let before = file.metadata()?;
            let modified = before.modified()?;
            if before.len() != job.size || initial.modified()? != modified {
                return Err(io::Error::other("archive changed before inspection"));
            }
            let mut hash = Sha256::new();
            let mut size = 0u64;
            let mut buffer = vec![0; BUFFER_BYTES];
            let mut read_elapsed = Duration::ZERO;
            let mut hash_elapsed = Duration::ZERO;
            loop {
                control.check()?;
                let started = Instant::now();
                let n = file.read(&mut buffer)?;
                read_elapsed += started.elapsed();
                if n == 0 {
                    break;
                }
                let started = Instant::now();
                hash.update(&buffer[..n]);
                hash_elapsed += started.elapsed();
                size += n as u64;
                let done = completed.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
                if size % (64 * 1024 * 1024) < n as u64 {
                    control.emit(
                        Phase::Inventory,
                        done.min(total) as usize,
                        total as usize,
                        Some(&resource),
                    )?;
                }
            }
            control.accumulated("inventory.read_bytes", &resource, size, read_elapsed);
            control.accumulated("inventory.sha256_bytes", &resource, size, hash_elapsed);
            control.emit(
                Phase::Inventory,
                completed.load(Ordering::Relaxed).min(total) as usize,
                total as usize,
                Some(&resource),
            )?;
            verify(&file.metadata()?, size, modified)?;
            verify(&fs::symlink_metadata(&job.path)?, size, modified)?;
            if size != job.size {
                return Err(io::Error::other("archive changed during inspection"));
            }
            Ok(Verified {
                archive: Archive {
                    path: job.components.clone(),
                    size,
                    sha256: hex::encode(hash.finalize()),
                },
                modified,
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let mut id = [0; 16];
            getrandom::fill(&mut id).unwrap();
            let root = std::env::temp_dir().join(format!("aetheris-hash-{}", hex::encode(id)));
            fs::create_dir(&root).unwrap();
            for i in 0..8 {
                fs::write(root.join(format!("{i}.ucas")), vec![i as u8; i * 65537]).unwrap();
            }
            Self(root)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn parallel_hashes_match_serial_and_progress_stays_on_the_caller() {
        let root = Fixture::new();
        let cancel = AtomicBool::new(false);
        let serial = inspect(&root.0, Some(1), &mut Control::new(&cancel, &mut |_| {})).unwrap();
        let caller = std::thread::current().id();
        let mut progress = Vec::new();
        let parallel = inspect(
            &root.0,
            Some(2),
            &mut Control::new(&cancel, &mut |p| {
                assert_eq!(std::thread::current().id(), caller);
                progress.push(p.completed);
            }),
        )
        .unwrap();
        assert_eq!(serial, parallel);
        for (i, entry) in parallel.iter().enumerate() {
            assert_eq!(entry.path, [format!("{i}.ucas")]);
            assert_eq!(
                entry.sha256,
                hex::encode(Sha256::digest(
                    fs::read(root.0.join(&entry.path[0])).unwrap()
                ))
            );
        }
        assert!(progress.windows(2).all(|p| p[0] <= p[1]));
        assert_eq!(
            progress.last().copied(),
            Some(parallel.iter().map(|a| a.size as usize).sum())
        );
    }
    #[test]
    fn cancellation_and_mutation_in_the_coordinator_never_return_an_inventory() {
        for cancel_run in [false, true] {
            let root = Fixture::new();
            let cancel = AtomicBool::new(false);
            let mut callbacks = 0;
            let result = inspect(
                &root.0,
                Some(2),
                &mut Control::new(&cancel, &mut |p| {
                    callbacks += 1;
                    if callbacks == 1 {
                        if cancel_run {
                            cancel.store(true, Ordering::Release);
                        } else {
                            fs::write(root.0.join(p.path.unwrap()), b"modified during inventory")
                                .unwrap();
                        }
                    }
                }),
            );
            assert!(result.is_err());
            if cancel_run {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
                assert_eq!(callbacks, 1);
            }
        }
    }
    #[test]
    #[ignore = "requires AETHERIS_TEST_CLIENT; hashes the complete real archive inventory twice without writing it"]
    fn real_parallel_inventory_matches_serial() {
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let mut baseline = None;
        for count in [1, 2] {
            let root = root.clone();
            let (archives, seconds) = std::thread::spawn(move || {
                #[cfg(windows)]
                unsafe {
                    use windows_sys::Win32::System::Threading::{
                        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST,
                    };
                    assert_ne!(
                        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST),
                        0
                    );
                }
                let cancel = AtomicBool::new(false);
                let mut last = Instant::now();
                let mut progress = |p: super::super::reader::Progress| {
                    if last.elapsed().as_secs() >= 10 {
                        eprintln!(
                            "Hash workers={count}, bytes={}/{}, file={}",
                            p.completed,
                            p.total,
                            p.path.as_deref().unwrap_or("")
                        );
                        last = Instant::now();
                    }
                };
                let started = Instant::now();
                let result = inspect(
                    &root,
                    Some(count),
                    &mut Control::new(&cancel, &mut progress),
                )
                .unwrap();
                (result, started.elapsed().as_secs_f64())
            })
            .join()
            .unwrap();
            eprintln!(
                "HASH_RESULT workers={count} files={} bytes={} seconds={seconds:.6}",
                archives.len(),
                archives.iter().map(|a| a.size).sum::<u64>()
            );
            if let Some(previous) = &baseline {
                assert_eq!(&archives, previous);
            } else {
                baseline = Some(archives);
            }
        }
    }
}
