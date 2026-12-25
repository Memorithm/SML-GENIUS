// A10 signed sufficient-statistics accumulation. Host validates every address,
// sign and aggregate event bound before submission; no floating point or fallback.
@group(0) @binding(0) var<storage, read> updates: array<u32>;
@group(0) @binding(1) var<storage, read_write> counts: array<atomic<i32>>;
@compute @workgroup_size(64)
fn add_events(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&updates) { return; }
    let event = updates[id.x];
    let index = event & 0x7fffffffu;
    if index >= arrayLength(&counts) { return; }
    let delta = select(1i, -1i, (event & 0x80000000u) != 0u);
    atomicAdd(&counts[index], delta);
}
