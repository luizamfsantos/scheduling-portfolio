//! Pumpkin for benchmarking in a browser:
//! `cargo build --release -p scheduling-cp --example pumpkin_wasm --target wasm32-unknown-unknown`,
//! then `wasm-bindgen --target web`.

#[cfg(target_arch = "wasm32")]
mod exports {
    use scheduling_cp::pumpkin;
    use scheduling_solvers::Params;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = performance)]
        fn now() -> f64;
    }

    /// Takes an instance and returns frames, both as JSON.
    #[wasm_bindgen]
    pub fn solve(instance: &str, seed: u32, time_limit_ms: u32) -> String {
        let instance = serde_json::from_str(instance).expect("instance");
        let params = Params {
            seed: u64::from(seed),
            time_limit_ms: Some(u64::from(time_limit_ms)),
            ..Params::default()
        };
        let started = now();
        let clock = move || (now() - started) as u64;
        let frames = pumpkin(&instance, &params, &clock).expect("solve");
        serde_json::to_string(&frames).expect("frames serialize")
    }
}
