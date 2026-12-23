//! 리뷰 보고서가 통과인지 본다.

use std::io;
use std::path::Path;

use guard_domain::Report;

use crate::port::ReportPort;

pub fn review_passed(reports: &dyn ReportPort, path: &Path) -> io::Result<bool> {
    let bytes = reports.read(path)?;
    Ok(match Report::read(&bytes) {
        Report::Json => reports.merge_ready(&bytes),
        Report::Text { passed } => passed,
    })
}
