//! Premiere のベンチマークビルドでだけ有効になるローカル計測。

use std::{
    fmt,
    fs::{File, OpenOptions},
    io::{self, Write},
    sync::{Mutex, OnceLock},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

struct Log {
    start: Instant,
    file: Mutex<File>,
}

impl Log {
    fn open() -> io::Result<Self> {
        let pid = std::process::id();
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let path =
            std::env::temp_dir().join(format!("Kinejolt-premiere-benchmark-{pid}-{epoch}.tsv"));
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        writeln!(file, "elapsed_us\tevent\tfields (key=value)")?;
        Ok(Self {
            start: Instant::now(),
            file: Mutex::new(file),
        })
    }
}

pub(crate) fn event(kind: &str, fields: fmt::Arguments<'_>) {
    static LOG: OnceLock<Option<Log>> = OnceLock::new();
    let Some(log) = LOG.get_or_init(|| match Log::open() {
        Ok(log) => Some(log),
        Err(error) => {
            crate::ae::log::warn!("Kinejolt benchmark log: {error}");
            None
        }
    }) else {
        return;
    };
    if let Ok(mut file) = log.file.lock() {
        let line = format!("{}\t{kind}\t{fields}\n", log.start.elapsed().as_micros());
        let _ = file.write_all(line.as_bytes());
    }
}

#[cfg(feature = "cuda")]
pub(crate) fn take_comparison_frame(width: usize, height: usize, seconds: f64) -> bool {
    type Target = (usize, usize, f64);
    static TARGETS: OnceLock<Option<Mutex<Vec<Target>>>> = OnceLock::new();
    let targets = TARGETS.get_or_init(|| {
        let targets = std::env::var("KINEJOLT_BENCHMARK_COMPARE_CUDA").ok()?;
        let parsed: Vec<Target> = targets
            .split(',')
            .filter_map(|entry| {
                let (size, time) = entry.trim().split_once('@')?;
                let (width, height) = size.split_once('x')?;
                let time: f64 = time.parse().ok()?;
                time.is_finite()
                    .then_some((width.parse().ok()?, height.parse().ok()?, time))
            })
            .take(8)
            .collect();
        (!parsed.is_empty()).then(|| Mutex::new(parsed))
    });
    let Some(Ok(mut targets)) = targets.as_ref().map(Mutex::lock) else {
        return false;
    };
    let count = targets.len();
    targets.retain(|&(w, h, t)| w != width || h != height || (seconds - t).abs() > 0.000_001);
    count != targets.len()
}
