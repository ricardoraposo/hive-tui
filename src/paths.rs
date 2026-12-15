use std::env;
use std::path::PathBuf;

pub fn home_dir() -> PathBuf {
    env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn hive_home() -> PathBuf {
    env::var_os("HIVE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".hive"))
}

pub fn state_dir() -> PathBuf {
    env::var_os("HIVE_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(hive_home)
}

pub fn hive_socket() -> PathBuf {
    env::var_os("HIVE_SOCK")
        .map(PathBuf::from)
        .unwrap_or_else(|| hive_home().join("hive.sock"))
}

pub fn seat_socket(name: &str) -> PathBuf {
    state_dir().join("sock").join(format!("{name}.sock"))
}

pub fn events_file(name: &str) -> PathBuf {
    state_dir().join("events").join(format!("{name}.ndjson"))
}

pub fn local_storage_dirs() -> Vec<PathBuf> {
    if let Some(dir) = env::var_os("HIVE_LOCAL_STORAGE") {
        return vec![PathBuf::from(dir)];
    }
    let home = home_dir();
    let tail = PathBuf::from("Local Storage").join("leveldb");
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    vec![
        config.join("Hive").join(&tail),
        home.join("Library").join("Application Support").join("Hive").join(&tail),
    ]
}
