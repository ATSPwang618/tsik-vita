//! Admission for speculative CPU output, not the encoded archive or GPU budget.
use std::sync::atomic::{AtomicBool, Ordering};
use knife_perf::memory_budget::{CPU_TARGET_HEADROOM, MIB};

pub const NORMAL: usize = 3 * MIB;
const MAX: usize = 4 * 960 * 1080;
const FLOOR: usize = CPU_TARGET_HEADROOM + 2 * MIB;
static LARGE_PENDING: AtomicBool = AtomicBool::new(false);

/// One oversized job, including its time in the ready queue. Stale results,
/// worker errors and normal consumption all release the same permit.
#[derive(Debug)]
pub struct Large(());
impl Drop for Large {
    fn drop(&mut self) { LARGE_PENDING.store(false, Ordering::Release); }
}

pub fn limit(need: usize, eligible: bool, headroom: impl FnOnce() -> Option<usize>,
             permit: &mut Option<Large>) -> Option<usize> {
    if need <= NORMAL { return Some(NORMAL); }
    if !eligible || need > MAX || headroom()? < FLOOR + need { return None; }
    LARGE_PENDING.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).ok()?;
    *permit = Some(Large(()));
    Some(need)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn img2228_requires_headroom_and_only_one_extra_large_result() {
        let need = 1019 * 1016 * 4;
        let mut first = None;
        let mut other = None;
        assert!(limit(need, true, || None, &mut first).is_none());
        assert!(limit(need, true, || Some(FLOOR + need - 1), &mut first).is_none());
        assert_eq!(limit(need, true, || Some(FLOOR + need), &mut first), Some(need));
        assert!(first.is_some());
        assert_eq!(limit(need, true, || Some(usize::MAX), &mut other), None);
        assert_eq!(limit(960*540*4, true, || panic!(), &mut other), Some(NORMAL));
        drop(first);
        assert_eq!(limit(need, true, || Some(FLOOR + need), &mut other), Some(need));
    }
    #[test]
    fn no_general_budget_increase_or_unbounded_allocations() {
        for (need, eligible) in [(NORMAL+1,false), (MAX+1,true), (usize::MAX,true)] {
            assert_eq!(limit(need, eligible, || panic!(), &mut None), None);
        }
    }
}
