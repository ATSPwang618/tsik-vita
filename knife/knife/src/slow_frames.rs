//! Low-cost, fixed-size story timing. A window covers completed loop intervals,
//! not GPU completion times. A single blocking load is not a sustained slowdown.
/// Fixed-size window totals. Timed submission includes admission and present;
/// it is deliberately not labelled as GPU execution time.
#[derive(Default)]
pub struct BattleTotals {
    pub groups: usize, pub stage_hits: usize, pub reused: usize, pub clipped: usize,
    pub mask_hits: usize, pub passes: usize, pub submit_us: u64,
    pub pixel_hits: usize, pub phases_us: [u64; 3],
}

#[derive(Default, Debug)]
pub struct Sample {
    pub scene: usize, pub pc0: usize, pub pc1: usize,
    pub frames: u32, pub wall_us: u64, pub update_us: u64, pub worst_us: u64,
    pub slow: u32, pub longest: u32, pub waiting: u32,
}
impl Sample {
    pub fn fps10(&self) -> u64 { u64::from(self.frames) * 10_000_000 / self.wall_us.max(1) }
    pub fn sustained(&self) -> bool { self.longest >= 4 && self.fps10() < 300 }
}
#[derive(Default)]
pub struct Window { current: Sample, run: u32 }
impl Window {
    pub fn same_scene(&self, scene: usize) -> bool {
        self.current.scene == scene
    }
    pub fn reset(&mut self) { *self = Self::default(); }
    pub fn record(&mut self, scene: usize, pc: usize, wall: u64, update: u64, waiting: bool) -> Option<Sample> {
        if self.current.scene != scene { self.reset(); }
        let s = &mut self.current;
        if s.frames == 0 { s.scene = scene; s.pc0 = pc; }
        s.pc1 = pc;
        s.frames += 1;
        s.wall_us += wall;
        s.update_us += update;
        s.worst_us = s.worst_us.max(wall);
        s.waiting += u32::from(waiting);
        if wall > 33_333 { s.slow += 1; }
        if slow_render(wall, waiting) { self.run = self.run.saturating_add(1); } else { self.run = 0; }
        s.longest = s.longest.max(self.run);
        if s.wall_us < 500_000 { return None; }
        let sample = std::mem::take(s);
        s.scene = scene;
        Some(sample)
    }
}

// Loading and suspend/resume gaps are reported, but not treated as heavy rendering.
fn slow_render(wall: u64, waiting: bool) -> bool {
    !waiting && wall > 33_333 && wall < 250_000
}

/// Keep the optimization on briefly after recovery instead of oscillating
/// between the heavy and light paths at the 30 FPS boundary.
#[derive(Default)]
pub struct Pressure {
    scene: Option<usize>,
    slow_run: u8,
    remaining: u64,
}
impl Pressure {
    pub fn update(&mut self, scene: usize, wall: u64, waiting: bool) -> bool {
        if self.scene != Some(scene) {
            *self = Self { scene: Some(scene), ..Self::default() };
        }
        self.remaining = self.remaining.saturating_sub(wall);
        self.slow_run = if slow_render(wall, waiting) {
            self.slow_run.saturating_add(1)
        } else { 0 };
        if self.slow_run >= 4 { self.remaining = 2_000_000; }
        self.remaining != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sustained_slow_frames_are_not_a_single_load_stall() {
        let mut w = Window::default();
        let s = w.record(467, 3300, 720_000, 700_000, true).unwrap();
        assert!(!s.sustained());
        assert_eq!(s.waiting, 1);
        for _ in 0..9 { assert!(w.record(467, 3384, 50_000, 1_000, false).is_none()); }
        let s = w.record(467, 3385, 50_000, 1_000, false).unwrap();
        assert!(s.sustained());
        assert_eq!((s.frames, s.slow, s.longest, s.pc0, s.pc1), (10,10,10,3384,3385));
        assert_eq!(s.fps10(), 200);
        assert_eq!(s.update_us, 10_000);
    }
    #[test]
    fn sustained_run_crosses_a_window_but_never_crosses_a_scene() {
        let mut w = Window::default();
        w.record(1,1,410_000,0,false);
        w.record(1,2,50_000,0,false);
        assert_eq!(w.record(1,3,50_000,0,false).unwrap().longest, 2);
        for _ in 0..2 { w.record(1,4,50_000,0,false); }
        assert_eq!(w.record(1,4,400_000,0,true).unwrap().longest, 4);
        assert!(!w.same_scene(2));
        assert_eq!(w.record(2,5,500_000,0,false).unwrap().longest, 0);
    }
    #[test]
    fn ignore_menu_scene_changes_and_isolated_slow_frames() {
        let mut w = Window::default();
        for _ in 0..6 { w.record(421, 2500, 60_000, 1500, false); }
        assert!(w.record(488, 4100, 150_000, 1000, false).is_none());
        w.reset();
        for i in 0..20 {
            if let Some(s) = w.record(488, 4200, if i%2==0 {34_000} else {16_000}, 111, false) {
                assert!(!s.sustained()); assert_eq!((s.slow,s.longest),(10,1)); return;
            }
        }
        panic!("missing window");
    }
}

#[test]
fn cache_pressure_requires_real_slow_frames_and_expires() {
    let mut p = Pressure::default();
    for _ in 0..8 { assert!(!p.update(1, 70_000, true)); }
    assert!(!p.update(1, 1_000_000, false));
    for _ in 0..3 { assert!(!p.update(1, 65_000, false)); }
    assert!(p.update(1, 65_000, false));
    assert!(p.update(1, 17_000, false));
    for _ in 0..120 { p.update(1, 17_000, false); }
    assert!(!p.update(1, 17_000, false));
    for _ in 0..4 { p.update(1, 65_000, false); }
    assert!(!p.update(2, 65_000, false));
}
