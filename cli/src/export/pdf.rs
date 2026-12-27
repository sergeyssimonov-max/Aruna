//! The PDF phase of the export: one PDF beside each XML document of the
//! package (owner's decisions of 2026-09-30, questions 1, 2, 3 and 11).
//!
//! It runs after the documents are written and before the inventory and the
//! manifest, inside the staging directory: a cancelled or failed run leaves
//! the reader's folder as it was by the same mechanism as every other phase.
//! Each document is read back from the staging directory, not held in memory
//! from its writing, so memory stays bounded. The batch shares the parsed
//! template and clears the Typst compilation cache after each render.
//!
//! A document Typst refuses, or one the model refuses, gets no PDF and a
//! record in the manifest, and the build goes on (`PDF-ACCEPTANCE.md` §5) –
//! as does one with two repeated clusters in a row (owner's decision of
//! 2026-10-02). A broken invariant of this program stops the whole build and
//! names the document and the invariant (`ArunaError::PdfInvariant`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::document::Document;
use crate::error::{ArunaError, Result};
use crate::job::{Job, Phase};
use crate::parse::{group_label, ManuscriptRecord};
use crate::pdf::{self, Fonts, PdfError, Template};
use crate::progress::Event;

use super::naming::{dir_component, pdf_path};
use super::Placed;

/// What became of one document's PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfState {
    /// Written, at this path relative to the package root.
    Built(PathBuf),
    /// The document model or Typst refused this manuscript, or its text clusters overlap.
    Refused(String),
}

impl PdfState {
    pub fn built(&self) -> Option<&Path> {
        match self {
            PdfState::Built(p) => Some(p),
            PdfState::Refused(_) => None,
        }
    }
}

/// How often the phase says how far it is: the PDFs take about a hundred
/// seconds on the whole corpus, a tick every 250 is two or three a second.
const PDFS_PER_TICK: usize = 250;

/// Builds the PDF of every placed document, in the order they were placed –
/// the one display order of the program – and writes each into the folder of
/// its XML, under the same name.
pub(super) fn write_pdfs(
    staging: &Path,
    documents: Vec<super::Document>,
    fonts: &Fonts,
    package_bytes: &mut super::PackageBytes,
    job: &Job<'_>,
) -> Result<super::PackageDocuments> {
    let total = documents.len();
    job.report(Event::WritingPdfs { documents: total });
    job.check(Phase::Exporting)?;
    let mut package = super::PackageDocuments::with_capacity(total);
    let mut built = 0usize;
    let template = Template::new(pdf::TEMPLATE);
    for (n, document) in documents.into_iter().enumerate() {
        // Between documents, as the XML phase asks: stopping here leaves the
        // staging directory to remove itself.
        job.check(Phase::Exporting)?;
        let state = one(
            staging,
            &document.record,
            &document.place,
            fonts,
            &template,
            package_bytes,
        )?;
        if matches!(state, PdfState::Built(_)) {
            built += 1;
        }
        package.push(document, state);
        let done = n + 1;
        if done.is_multiple_of(PDFS_PER_TICK) || done == total {
            job.report(Event::PdfsWritten { done, built, total });
        }
    }
    Ok(package)
}

/// A broken invariant of the PDF phase: the build stops, nothing is published,
/// a defect of the program and not of the data (owner's decision 4.4 of
/// 2026-10-18). `document` is the path inside the package; the console and the
/// window name it, and the rule it broke.
pub(crate) fn invariant_broken(document: &str, invariant: &str) -> ArunaError {
    ArunaError::PdfInvariant {
        document: Some(document.to_string()),
        invariant: invariant.to_string(),
    }
}

/// One document: read back, laid out, built, written.
fn one(
    staging: &Path,
    record: &ManuscriptRecord,
    place: &Placed,
    fonts: &Fonts,
    template: &Template<'_>,
    package_bytes: &mut super::PackageBytes,
) -> Result<PdfState> {
    let xml_path = staging.join(&place.relative);
    let bytes = fs::read(&xml_path).map_err(ArunaError::io(&xml_path))?;
    let doc = match Document::read(&bytes) {
        Ok(doc) => doc,
        Err(refusal) => return Ok(PdfState::Refused(format!("the document model: {refusal}"))),
    };
    let relative = pdf_path(&place.relative);
    let ident = relative.to_string_lossy();
    let group = dir_component(group_label(record));
    match pdf::render_with_template(&doc, &group, &place.label, &ident, fonts, template) {
        Ok(rendered) => {
            let out = staging.join(&relative);
            // Against the ceiling by the bytes in hand, before the file is
            // there: a PDF the package has no room for is not created.
            package_bytes.write(rendered.pdf.len(), || {
                // `create_new`, as the XML phase writes: two documents never
                // share a PDF, because two never share an XML path (`place`).
                let mut handle = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&out)
                    .map_err(ArunaError::io(&out))?;
                std::io::Write::write_all(&mut handle, &rendered.pdf).map_err(ArunaError::io(&out))
            })?;
            Ok(PdfState::Built(relative))
        }
        Err(error) => not_built(&place.relative, error),
    }
}

/// What a PDF that was not built comes to: the document refused with a
/// record, or the build stopped.
fn not_built(document: &Path, error: PdfError) -> Result<PdfState> {
    match error {
        PdfError::Document(messages) => {
            Ok(PdfState::Refused(format!("Typst: {}", messages.join("; "))))
        }
        // Owner's decision of 2026-10-02: this document only, recorded.
        clusters @ PdfError::Clusters { .. } => Ok(PdfState::Refused(clusters.to_string())),
        PdfError::Fonts(error) => Err(error),
        PdfError::Invariant(invariant) => Err(invariant_broken(
            &document.to_string_lossy(),
            &invariant.to_string(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A broken invariant stops the build as `pdf_invariant`**, naming the
    /// document and the invariant (owner's decision 4.4 of 2026-10-18). No
    /// document of a corpus reaches an invariant (that is what makes it one),
    /// so the telling is held here.
    #[test]
    fn a_broken_invariant_names_the_document_and_the_invariant() {
        let err = not_built(
            Path::new("CTH 12/IBoT 1.3.xml"),
            PdfError::Invariant(crate::pdf::Invariant::World),
        )
        .expect_err("the build stops");
        let text = err.to_string();
        assert!(text.contains("CTH 12/IBoT 1.3.xml"), "{text}");
        assert!(
            text.contains("broke an invariant of this program"),
            "{text}"
        );
        assert!(
            text.contains("the world of the template could not be built"),
            "{text}"
        );
        assert!(
            matches!(&err, ArunaError::PdfInvariant { document: Some(d), .. } if d == "CTH 12/IBoT 1.3.xml"),
            "{err:?}"
        );
        let failure = crate::app::Failure::of(&err);
        assert_eq!(failure.code, "pdf_invariant");
        assert_eq!(failure.phase, Some(crate::job::Phase::Exporting));
        assert!(!failure.retryable);
        assert_eq!(failure.message, "CTH 12/IBoT 1.3.xml");
    }

    /// The two refusals of one document are records, not stops.
    #[test]
    fn a_refused_document_is_recorded_and_the_build_goes_on() {
        let refused = |e| not_built(Path::new("CTH 1/A.xml"), e);
        assert_eq!(
            refused(PdfError::Document(vec!["a".into(), "b".into()])).ok(),
            Some(PdfState::Refused("Typst: a; b".into()))
        );
        assert_eq!(
            refused(PdfError::Clusters { page: 2, mcid: 7 }).ok(),
            Some(PdfState::Refused(
                "page 2: two repeated clusters overlap at MCID 7".into()
            ))
        );
    }
}
