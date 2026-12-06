use std::sync::{Arc, Mutex, OnceLock};

// 【B13】三个测试共用同一个全局 OPENING 标志，并行跑会互相干扰（实测：
// 单独跑通过、并行跑失败）。用一把测试级互斥锁强制串行。
static TEST_LOCK: Mutex<()> = Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner())
}

static OPENING: OnceLock<Arc<Mutex<bool>>> = OnceLock::new();
fn opening_flag() -> &'static Arc<Mutex<bool>> {
    OPENING.get_or_init(|| Arc::new(Mutex::new(false)))
}

struct OpeningGuard { flag: Arc<Mutex<bool>> }
impl OpeningGuard {
    fn acquire() -> Option<Self> {
        let flag = opening_flag().clone();
        { let mut f = flag.lock().unwrap(); if *f { return None; } *f = true; }
        Some(Self { flag })
    }
}
impl Drop for OpeningGuard {
    fn drop(&mut self) {
        match self.flag.lock() {
            Ok(mut g) => *g = false,
            Err(p) => *p.into_inner() = false,
        }
    }
}

fn early_return_path() {
    let Some(_g) = OpeningGuard::acquire() else { panic!("should acquire") };
    if true { return; }
}

fn panicking_path() {
    let Some(_g) = OpeningGuard::acquire() else { panic!("should acquire") };
    panic!("boom");
}

#[test]
fn guard_clears_on_early_return() {
    let _serial = serial();
    early_return_path();
    let v = { let g = opening_flag().lock().unwrap_or_else(|p| p.into_inner()); *g };
    assert_eq!(v, false, "提前返回后标记应为 false");
    assert!(OpeningGuard::acquire().is_some(), "应能再次占位");
}

#[test]
fn guard_clears_on_panic() {
    let _serial = serial();
    let r = std::panic::catch_unwind(|| panicking_path());
    assert!(r.is_err(), "应 panic");
    let v = { let g = opening_flag().lock().unwrap_or_else(|p| p.into_inner()); *g };
    assert_eq!(v, false, "panic 后标记应被清（中毒路径）");
}

#[test]
fn guard_blocks_concurrent() {
    let _serial = serial();
    let g = OpeningGuard::acquire().expect("首次应成功");
    assert!(OpeningGuard::acquire().is_none(), "占位中第二次应被拒");
    drop(g);
    assert!(OpeningGuard::acquire().is_some(), "释放后应能再占位");
}
