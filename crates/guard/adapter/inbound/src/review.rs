//! `bcode review-verdict FILE`. 통과한 리뷰 보고서면 0, 아니면 1, 쓰는 법이 틀리면 2.

use std::ffi::OsString;
use std::io::Write;
use std::path::Path;

use guard_application::port::ReportPort;
use guard_application::review_passed;

pub fn review_verdict(args: Vec<OsString>, reports: &dyn ReportPort, err: &mut dyn Write) -> u8 {
    let [file] = args.as_slice() else {
        drop(writeln!(err, "쓰는 법: bcode review-verdict FILE"));
        return 2;
    };
    match review_passed(reports, Path::new(file)) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(e) => {
            drop(writeln!(err, "bcode: 보고서를 읽지 못했다: {e}"));
            1
        }
    }
}
