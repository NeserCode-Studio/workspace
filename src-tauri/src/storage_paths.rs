use std::path::{Path, PathBuf};

pub fn data_root(executable: &Path) -> std::io::Result<PathBuf> {
    executable
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.join("data"))
        .ok_or_else(|| std::io::Error::other("cannot determine application directory"))
}

pub fn prepare_data_root(executable: &Path) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let root = data_root(executable)?;
    std::fs::create_dir_all(&root)?;
    let probe = root.join(format!(".write-check-{}", uuid::Uuid::new_v4()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?;
        file.write_all(b"portable storage check")?;
        file.sync_all()
    })();
    let cleanup = std::fs::remove_file(&probe);
    result?;
    cleanup?;
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_is_relative_to_executable_not_working_directory() {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../.agent/tmp/portable-path-tests")
            .join(uuid::Uuid::new_v4().to_string());
        let executable = directory.join("workspace.exe");
        assert_eq!(data_root(&executable).unwrap(), directory.join("data"));
        assert_eq!(
            prepare_data_root(&executable).unwrap(),
            directory.join("data")
        );
        assert_eq!(
            std::fs::read_dir(directory.join("data")).unwrap().count(),
            0
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn invalid_or_unwritable_roots_do_not_fall_back() {
        assert!(data_root(Path::new("workspace.exe")).is_err());
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../.agent/tmp/portable-path-tests")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("data"), b"not a directory").unwrap();
        assert!(prepare_data_root(&directory.join("workspace.exe")).is_err());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
