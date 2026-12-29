//! Finding the PDFs of exams and solutions on disk.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PdfKind {
    Exam,
    Solution,
}

impl PdfKind {
    pub fn folder(self) -> &'static str {
        match self {
            PdfKind::Exam => "pdf",
            PdfKind::Solution => "solutions",
        }
    }
}

/// The folders that may hold `pdf/{exam_id}.pdf` and `solutions/{exam_id}.pdf`, in order of preference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfFolders {
    roots: Vec<PathBuf>,
    download_to: Option<PathBuf>,
}

impl PdfFolders {
    /// `$BAGRUT_DB_DATA`, then `data` beside the program or in any folder above it, then
    /// `%LOCALAPPDATA%\Bagrut DB`, which is also where downloads go.
    pub fn from_env() -> PdfFolders {
        let var = |n| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        PdfFolders::new(var("BAGRUT_DB_DATA"), std::env::current_exe().ok().as_deref(), var("LOCALAPPDATA"))
    }

    pub fn new(data: Option<PathBuf>, exe: Option<&Path>, local_app_data: Option<PathBuf>) -> PdfFolders {
        let download_to = local_app_data.map(|d| d.join("Bagrut DB"));
        let mut roots: Vec<PathBuf> = data.into_iter().collect();
        roots.extend(exe.into_iter().flat_map(|e| e.ancestors().skip(1)).map(|d| d.join("data")));
        roots.retain(|f| f.is_dir());
        roots.extend(download_to.clone());
        PdfFolders { roots, download_to }
    }

    pub fn find(&self, kind: PdfKind, exam_id: &str) -> Option<PathBuf> {
        if crate::own::is_own(exam_id) {
            let own = crate::own::OwnExams::at(self.download_root()?).pdf(exam_id);
            return Some(own).filter(|p| kind == PdfKind::Exam && p.is_file());
        }
        let name = format!("{exam_id}.pdf");
        self.roots.iter().map(|r| r.join(kind.folder()).join(&name)).find(|p| p.is_file())
    }

    /// Where missing PDFs should be downloaded to; see [`crate::download::download`].
    pub fn download_root(&self) -> Option<&Path> {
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
        put("local/Bagrut DB/pdf", "b");
        put("local/Bagrut DB/pdf", "c");
        let exe = t.path().join("app/target/release/bagrut-db.exe");
        let local = t.path().join("local");
        let f = PdfFolders::new(Some(t.path().join("env")), Some(&exe), Some(local.clone()));
        let found = |id: &str| f.find(PdfKind::Exam, id).map(|p| fs::read_to_string(p).unwrap());
        assert_eq!(found("a").as_deref(), Some("env/pdf"));
        assert_eq!(found("b").as_deref(), Some("app/data/pdf"));
        assert_eq!(found("c").as_deref(), Some("local/Bagrut DB/pdf"));
        assert_eq!(found("d"), None);
        assert_eq!(f.download_root(), Some(local.join("Bagrut DB").as_path()));
        put("local/Bagrut DB/solutions", "a");
        put("app/data/solutions", "a");
        let solution = f.find(PdfKind::Solution, "a").unwrap();
        assert_eq!(fs::read_to_string(solution).unwrap(), "app/data/solutions");
        assert_eq!(f.find(PdfKind::Solution, "b"), None);
    }

    #[test]
    fn a_folder_created_later_by_a_download_is_seen() {
        let t = TempDir::new();
        let f = PdfFolders::new(None, None, Some(t.path().into()));
        assert_eq!(f.find(PdfKind::Exam, "a"), None);
        fs::create_dir_all(f.download_root().unwrap().join("pdf")).unwrap();
        fs::write(f.download_root().unwrap().join("pdf").join("a.pdf"), "x").unwrap();
        assert!(f.find(PdfKind::Exam, "a").is_some());
    }
}
