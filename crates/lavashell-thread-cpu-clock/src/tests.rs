// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_later_stamp_never_reads_before_an_earlier_one_on_the_same_thread()
-> Result<(), ThreadCpuClockError> {
    let earlier = ThreadCpuStamp::now()?;
    let later = ThreadCpuStamp::now()?;
    assert_eq!(later.until(earlier), Duration::ZERO);
    Ok(())
}
