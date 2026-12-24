// Portable native ANF program. One invocation owns one independent packed
// 64-lane block (two u32 halves). No cross-block state or global ANF expansion.
struct Record { a: vec4<u32>, b: vec4<u32> }
struct Params {
    blocks: u32,
    inputs: u32,
    scratch_words: u32,
    output: u32,
    records: u32,
    policy: u32,
    spare0: u32,
    spare1: u32,
}
@group(0) @binding(0) var<storage, read> code: array<Record>;
@group(0) @binding(1) var<storage, read> source: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read_write> scratch: array<vec2<u32>>;
@group(0) @binding(3) var<storage, read_write> receipt: array<u32>;
@group(0) @binding(4) var<uniform> params: Params;

fn truth2(table: u32, left: vec2<u32>, right: vec2<u32>) -> vec2<u32> {
    var result = vec2<u32>(0u);
    if ((table & 1u) != 0u) { result = result | ((~left) & (~right)); }
    if ((table & 2u) != 0u) { result = result | (left & (~right)); }
    if ((table & 4u) != 0u) { result = result | ((~left) & right); }
    if ((table & 8u) != 0u) { result = result | (left & right); }
    return result;
}

@compute @workgroup_size(64)
fn anf_program(@builtin(global_invocation_id) id: vec3<u32>) {
    let block = id.x;
    if (block >= params.blocks) { return; }
    let base = block * params.scratch_words;
    let src = block * params.inputs;
    let full = vec2<u32>(0xffffffffu);
    let zero = vec2<u32>(0u);
    for (var i = 0u; i < params.inputs; i += 1u) {
        scratch[base + i] = source[src + i];
    }
    var pc = 0u;
    var prune = false;
    var truth_nodes = 0u;
    var wide_nodes = 0u;
    var pruned = 0u;
    var skipped = 0u;
    var sample_ands = 0u;
    var prefix_ands = 0u;
    loop {
        if (pc >= params.records) { break; }
        let r = code[pc];
        switch r.a.x {
            case 1u: {
                scratch[base + r.a.y] = truth2(r.b.x, scratch[base + r.a.z], scratch[base + r.a.w]);
                truth_nodes += 1u;
                pc += 1u;
            }
            case 2u: {
                wide_nodes += 1u;
                scratch[base + r.a.y] = select(zero, full, r.b.x != 0u);
                scratch[base + r.b.z] = full;
                let probes = r.a.w;
                let dense = r.b.y != 0u;
                prune = !dense && params.policy == 1u;
                if (!dense && params.policy == 2u && r.a.z >= 256u && probes >= 4u) {
                    var zeros = 0u;
                    for (var i = 0u; i < probes; i += 1u) {
                        let q = code[pc + 1u + i].a;
                        let x = scratch[base + q.y] & scratch[base + q.z] & scratch[base + q.w];
                        zeros += select(0u, 1u, all(x == zero));
                    }
                    sample_ands += 2u * probes;
                    prune = 2u * zeros >= probes;
                }
                pruned += select(0u, 1u, prune);
                pc += 1u + probes;
            }
            case 4u: {
                let v = scratch[base + r.a.z] & scratch[base + r.a.w];
                scratch[base + r.a.y] = v;
                prefix_ands += 1u;
                if (prune && all(v == zero)) {
                    skipped += r.b.x - pc - 1u;
                    pc = r.b.x;
                } else {
                    if (r.b.y != 0u) {
                        scratch[base + r.b.z] = scratch[base + r.b.z] ^ v;
                    }
                    pc += 1u;
                }
            }
            default: {
                // The typed host plan cannot emit or execute an unknown
                // opcode. Mark failure if invariants are ever broken.
                receipt[block * 8u + 7u] = 0xffffffffu;
                return;
            }
        }
    }
    let output_word = scratch[base + params.output];
    let r = block * 8u;
    receipt[r] = output_word.x;
    receipt[r + 1u] = output_word.y;
    receipt[r + 2u] = truth_nodes;
    receipt[r + 3u] = wide_nodes;
    receipt[r + 4u] = pruned;
    receipt[r + 5u] = skipped;
    receipt[r + 6u] = sample_ands;
    receipt[r + 7u] = prefix_ands;
}
