//! The versions of an uncommitted file as texts, and back to the bytes git stores: in the
//! encoding of the file, as its buffer reads it, and without the byte order mark.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure, Result};
use futures_util::FutureExt;
use vortex_core::encoding::{self, Encoding};
use vortex_core::Rope;
use vortex_vcs::FileChange;
use vortex_view::document::{read_to_string, to_writer};
use vortex_view::Editor;

/// A version of a file.
#[derive(Clone)]
pub(crate) struct Version {
    pub text: String,
    encoding: &'static Encoding,
    bom: bool,
}

impl Version {
    /// `bytes` as a text: UTF-8 when they are, else in the encoding of another version of the
    /// file, else in the one that a buffer would find. `None` for a binary file.
    pub(crate) fn decode(bytes: Vec<u8>, like: Option<&Version>) -> Option<Self> {
        let like = like.map(|like| like.encoding);
        if let Some((encoding, _)) = Encoding::for_bom(&bytes) {
            let (text, ..) = read_to_string(&mut bytes.as_slice(), Some(encoding)).ok()?;
            return Some(Self {
                text,
                encoding,
                bom: true,
            });
        }
        let ascii = bytes.is_ascii();
        let bytes = match String::from_utf8(bytes) {
            Ok(text) => {
                return Some(Self {
                    text,
                    encoding: like.filter(|_| ascii).unwrap_or(encoding::UTF_8),
                    bom: false,
                })
            }
            Err(err) => err.into_bytes(),
        };
        if vortex_view::hex::is_binary(&bytes) || bytes.contains(&0) {
            return None;
        }
        let like = like.filter(|like| *like != encoding::UTF_8);
        let (text, encoding, _) = read_to_string(&mut bytes.as_slice(), like).ok()?;
        Some(Self {
            text,
            encoding,
            bom: false,
        })
    }

    /// `text` as the bytes of this version of the file. An error when they wouldn't be read as
    /// that text again.
    pub(crate) fn encode(&self, text: &str) -> Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity(text.len());
        to_writer(&mut bytes, (self.encoding, self.bom), &Rope::from_str(text))
            .now_or_never()
            .expect("a vector is written without waiting")?;
        let read = read_to_string(&mut bytes.as_slice(), Some(self.encoding))?;
        ensure!(
            read.0 == text,
            "the index has the file as {}, which can't store these lines",
            self.encoding.name()
        );
        Ok(bytes)
    }
}

/// The working tree's version of the file at `path`: its buffer when it is open, else what is on
/// disk. `None` when there is no file.
pub(crate) fn working_tree(editor: &Editor, path: &Path) -> Result<Option<Version>> {
    if let Some(doc) = editor.document_by_path(path) {
        return Ok(Some(Version {
            text: doc.text().to_string(),
            encoding: doc.encoding(),
            bom: doc.has_bom(),
        }));
    }
    match std::fs::read(path) {
        Ok(bytes) => match Version::decode(bytes, None) {
            Some(version) => Ok(Some(version)),
            None => bail!("{} is a binary file", super::relative(path)),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(anyhow!("failed to read {}: {err}", super::relative(path))),
    }
}

/// What the index has of a changed file.
pub(crate) struct Index {
    /// `None` when it isn't in the index.
    pub version: Option<Version>,
    /// The path it has there, when that is still the old one of a file that was moved.
    pub moved_from: Option<PathBuf>,
}

/// The index version of `change`: of its old path, for a file that was moved without telling git.
/// `work` is the working tree's version of it.
pub(crate) fn index(
    editor: &Editor,
    change: &FileChange,
    work: Option<&Version>,
    trust_full: bool,
) -> Result<Index> {
    let path = change.path();
    let read = |path: &Path| -> Result<Option<Version>> {
        let bytes = editor.diff_providers.index_file(path, trust_full)?;
        let version = bytes.map(|bytes| {
            Version::decode(bytes, work).ok_or_else(|| anyhow!("the index has a binary file"))
        });
        version.transpose()
    };
    let version = read(path)?;
    if version.is_none() {
        if let FileChange::Renamed { from_path, .. } = change {
            if let Some(version) = read(from_path)? {
                return Ok(Index {
                    version: Some(version),
                    moved_from: Some(from_path.clone()),
                });
            }
        }
    }
    Ok(Index {
        version,
        moved_from: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there_and_back(bytes: &[u8], text: &str) -> Version {
        let version = Version::decode(bytes.to_vec(), None).unwrap();
        assert_eq!(version.text, text);
        assert_eq!(version.encode(text).unwrap(), bytes);
        version
    }

    #[test]
    fn encodings() {
        there_and_back("a\né\n".as_bytes(), "a\né\n");
        there_and_back(b"\xef\xbb\xbfa\n", "a\n");
        there_and_back(b"\xff\xfea\0\n\0", "a\n");
        let latin = there_and_back(b"caf\xe9 cr\xe8me br\xfbl\xe9e\n", "café crème brûlée\n");
        assert!(latin.encode("日本\n").is_err());
        // a version without such a letter is taken for the same encoding
        let index = Version::decode(b"cafe\n".to_vec(), Some(&latin)).unwrap();
        assert_eq!(index.encode("caf\u{e9}\n").unwrap(), b"caf\xe9\n");
        // one in UTF-8 stays in it
        let index = Version::decode("é\n".as_bytes().to_vec(), Some(&latin)).unwrap();
        assert_eq!(index.encode("è\n").unwrap(), "è\n".as_bytes());
        assert!(Version::decode(b"\x89PNG\0\0\xff".to_vec(), None).is_none());
    }
}
