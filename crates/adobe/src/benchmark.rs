//! ベンチマークビルドでだけ有効になるローカル計測。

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
        let path = std::env::temp_dir().join(format!("Kinejolt-benchmark-{pid}-{epoch}.tsv"));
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
