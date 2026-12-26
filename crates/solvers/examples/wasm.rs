//! The heuristics as a bare wasm module, for benchmarking in a browser:
//! `cargo build --release -p scheduling-solvers --example wasm --target wasm32-unknown-unknown`.
//!
//! The host provides `env.now()` in milliseconds, writes an instance as JSON at
//! `alloc(len)`, calls `solve` and reads `output_len()` bytes of frames as JSON.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[cfg(target_arch = "wasm32")]
mod exports {
    use std::cell::RefCell;

    use scheduling_solvers::{Params, annealing, grasp};

    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        safe fn now() -> f64;
    }

    thread_local! {
        static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn alloc(len: usize) -> *mut u8 {
        INPUT.with_borrow_mut(|input| {
            input.resize(len, 0);
            input.as_mut_ptr()
        })
    }

    /// `solver` is 0 for annealing and 1 for GRASP. Returns the output's address.
    #[unsafe(no_mangle)]
    pub extern "C" fn solve(solver: u32, seed: u32, time_limit_ms: u32) -> *const u8 {
        let instance = INPUT.with_borrow(|input| serde_json::from_slice(input).expect("instance"));
        let params = Params {
            seed: u64::from(seed),
            time_limit_ms: Some(u64::from(time_limit_ms)),
            max_evaluations: u64::MAX,
        };
        let started = now();
        let clock = move || (now() - started) as u64;
        let solver = if solver == 0 { annealing } else { grasp };
        let frames = solver(&instance, &params, &clock).expect("solve");
        OUTPUT.with_borrow_mut(|output| {
            *output = serde_json::to_vec(&frames).expect("frames serialize");
            output.as_ptr()
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn output_len() -> usize {
        OUTPUT.with_borrow(Vec::len)
    }
}
