//! Finding the exam PDFs on disk.

use std::path::{Path, PathBuf};

/// The folders that may hold `{exam_id}.pdf`, in order of preference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfFolders {
    folders: Vec<PathBuf>,
    download_to: Option<PathBuf>,
}

impl PdfFolders {
    /// `$BAGRUCHIVE_DATA/pdf`, then `data/pdf` beside the program or in any folder above it, then
    /// `%LOCALAPPDATA%\Bagruchive\pdf`, which is also where downloads go.
    pub fn from_env() -> PdfFolders {
        let var = |n| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        PdfFolders::new(var("BAGRUCHIVE_DATA"), std::env::current_exe().ok().as_deref(), var("LOCALAPPDATA"))
    }

    pub fn new(data: Option<PathBuf>, exe: Option<&Path>, local_app_data: Option<PathBuf>) -> PdfFolders {
        let download_to = local_app_data.map(|d| d.join("Bagruchive").join("pdf"));
        let mut folders: Vec<PathBuf> = data.map(|d| d.join("pdf")).into_iter().collect();
        folders.extend(exe.into_iter().flat_map(|e| e.ancestors().skip(1)).map(|d| d.join("data").join("pdf")));
        folders.retain(|f| f.is_dir());
        folders.extend(download_to.clone());
        PdfFolders { folders, download_to }
    }

    pub fn find(&self, exam_id: &str) -> Option<PathBuf> {
        self.folders.iter().map(|f| f.join(format!("{exam_id}.pdf"))).find(|p| p.is_file())
    }

    /// Where missing PDFs should be downloaded to.
    pub fn download_dir(&self) -> Option<&Path> {
        self.download_to.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use std::fs;

    #[test]
    fn order_of_folders() {
        let t = TempDir::new();
        let put = |dir: &str, id: &str| {
            let d = t.path().join(dir);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join(format!("{id}.pdf")), dir).unwrap();
        };
        put("env/pdf", "a");
        put("app/data/pdf", "a");
        put("app/data/pdf", "b");
        put("local/Bagruchive/pdf", "b");
        put("local/Bagruchive/pdf", "c");
        let exe = t.path().join("app/target/release/bagruchive.exe");
        let local = t.path().join("local");
        let f = PdfFolders::new(Some(t.path().join("env")), Some(&exe), Some(local.clone()));
        let found = |id: &str| f.find(id).map(|p| fs::read_to_string(p).unwrap());
        assert_eq!(found("a").as_deref(), Some("env/pdf"));
        assert_eq!(found("b").as_deref(), Some("app/data/pdf"));
        assert_eq!(found("c").as_deref(), Some("local/Bagruchive/pdf"));
        assert_eq!(found("d"), None);
        assert_eq!(f.download_dir(), Some(local.join("Bagruchive/pdf").as_path()));
    }

    #[test]
    fn a_folder_created_later_by_a_download_is_seen() {
        let t = TempDir::new();
        let f = PdfFolders::new(None, None, Some(t.path().into()));
        assert_eq!(f.find("a"), None);
        fs::create_dir_all(f.download_dir().unwrap()).unwrap();
        fs::write(f.download_dir().unwrap().join("a.pdf"), "x").unwrap();
        assert!(f.find("a").is_some());
    }
}
