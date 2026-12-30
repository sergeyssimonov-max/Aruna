//! Чтение одного проверенного файла без перехода по ссылке на Unix.
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// Для одноразового чтения. При обходе изданий используйте
/// [read_regular_into] с общим буфером и уже полученными метаданными.
pub fn read_regular(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    let mut bytes = Vec::new();
    read_regular_into(path, &meta, limit, &mut bytes)?;
    Ok(bytes)
}

/// Read a regular file into reusable storage. Supply the result of
/// `symlink_metadata` for this path so links and pipes are rejected before open.
/// A short read or even one byte beyond the observed size invalidates the result.
pub fn read_regular_into(
    path: &Path,
    metadata: &std::fs::Metadata,
    limit: u64,
    bytes: &mut Vec<u8>,
) -> io::Result<()> {
    bytes.clear();
    let size = metadata.len();
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    if !metadata.is_file() || size > limit {
        return Err(invalid());
    }
    let bound = size.checked_add(1).ok_or_else(invalid)?;
    // Keep room for a slightly larger edition without keeping two large
    // allocations alive. Small files keep their exact size.
    const MIB: u64 = 1024 * 1024;
    let reserve = if size >= MIB {
        size.checked_next_multiple_of(MIB)
            .unwrap_or(size)
            .min(limit)
    } else {
        size
    };
    let capacity =
        usize::try_from(reserve.checked_add(1).ok_or_else(invalid)?).map_err(|_| invalid())?;
    bytes
        .try_reserve_exact(capacity)
        .map_err(|_| io::ErrorKind::OutOfMemory)?;
    let file = open_regular(path)?;
    if !same_version(metadata, &file.metadata()?) {
        return Err(invalid());
    }
    read_opened(&file, metadata, bound, bytes)
}

// После открытия проверяем именно прочитанный дескриптор, даже если
// по исходному пути уже опубликовано другое издание.
fn read_opened(
    file: &File,
    metadata: &std::fs::Metadata,
    bound: u64,
    bytes: &mut Vec<u8>,
) -> io::Result<()> {
    let result = file
        .take(bound)
        .read_to_end(bytes)
        .and_then(|_| file.metadata());
    let after = result.inspect_err(|_| bytes.clear())?;
    if bytes.len() as u64 != metadata.len() || !same_version(metadata, &after) {
        bytes.clear();
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

// Между symlink_metadata и открытием путь может смениться. Не следуем
// за ссылкой и не блокируем поток, если вместо файла теперь канал.
#[cfg(unix)]
fn open_regular(path: &Path) -> io::Result<File> {
    use rustix::fs::{open, Mode, OFlags};
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    Ok(File::from(open(path, flags, Mode::empty())?))
}

#[cfg(not(unix))]
fn open_regular(path: &Path) -> io::Result<File> {
    File::open(path)
}

fn same_version(expected: &std::fs::Metadata, opened: &std::fs::Metadata) -> bool {
    if !opened.is_file() || expected.len() != opened.len() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        expected.dev() == opened.dev()
            && expected.ino() == opened.ino()
            && expected.ctime() == opened.ctime()
            && expected.ctime_nsec() == opened.ctime_nsec()
    }
    #[cfg(not(unix))]
    {
        expected.modified().ok() == opened.modified().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn owned_read_preserves_missing_and_invalid_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        assert_eq!(
            read_regular(&path, 4).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        std::fs::write(&path, b"abcd").unwrap();
        assert_eq!(
            read_regular(&path, 3).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(read_regular(&path, 4).unwrap(), b"abcd");
    }

    #[test]
    fn failed_reopen_never_returns_bytes_from_the_previous_edition() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("manifest.json");
        fs::write(&file, b"{}").unwrap();
        let meta = file.symlink_metadata().unwrap();
        let mut bytes = read_regular(&file, 2).unwrap();

        fs::remove_file(&file).unwrap();
        let err = read_regular_into(&file, &meta, 2, &mut bytes).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(bytes.is_empty());

        fs::write(&file, b"").unwrap();
        assert!(read_regular_into(&file, &meta, 2, &mut bytes).is_err());
        assert!(bytes.is_empty());
        assert!(read_regular(&file, 0).unwrap().is_empty());

        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert_eq!(
            read_regular(&file, 2).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(crate::editions::installed_named(dir.path(), "TLHdig_Beta_0.4").is_err());
        fs::remove_dir(&file).unwrap();
        assert!(
            crate::editions::installed_named(dir.path(), "TLHdig_Beta_0.4")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn changed_during_read_discards_partial_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.json");
        fs::write(&path, b"abcd").unwrap();
        let file = open_regular(&path).unwrap();
        let meta = file.metadata().unwrap();
        let mut bytes = Vec::new();
        for changed in [b"abc".as_slice(), b"abcdef"] {
            fs::write(&path, changed).unwrap();
            let err = read_opened(&file, &meta, 5, &mut bytes).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidData);
            assert!(bytes.is_empty());
            std::io::Seek::rewind(&mut &file).unwrap();
        }
        let write_only = File::options().write(true).open(&path).unwrap();
        let err = read_opened(&write_only, &meta, 5, &mut bytes).unwrap_err();
        assert_ne!(err.kind(), io::ErrorKind::InvalidData);
        assert!(bytes.is_empty());
    }
}
