// One workgroup per premise/hypothesis. All fields are little-endian u32.
// Query: serial, slot, anchor, count, ids[4], terms[8], SBG input[8].
// Reply: serial, slot, eight words delivered to the native Delta-KV cycle.
@group(0) @binding(0) var<storage, read> anchors: array<u32>;
@group(0) @binding(1) var<storage, read> bank: array<u32>;
@group(0) @binding(2) var<storage, read> queries: array<u32>;
@group(0) @binding(3) var<storage, read_write> replies: array<u32>;
var<workgroup> pooled: array<vec3<u32>, 8>;

// Constant, singleton and ordered pair rows of the selected dense POSIT-256.
fn anchor_word(q: u32, lane: u32) -> u32 {
    let a = queries[q + 2u] * 32897u * 8u + lane;
    var value = anchors[a];
    for (var i = 0u; i < 8u; i++) {
        var left = queries[q + 16u + i];
        while left != 0u {
            let x = 32u * i + firstTrailingBit(left);
            left &= left - 1u;
            value ^= anchors[a + 8u * (1u + x)];
            for (var j = i; j < 8u; j++) {
                var right = select(queries[q + 16u + j], left, j == i);
                while right != 0u {
                    let y = 32u * j + firstTrailingBit(right);
                    right &= right - 1u;
                    let pair = 257u + x * (511u - x) / 2u + y - x - 1u;
                    value ^= anchors[a + 8u * pair];
                }
            }
        }
    }
    return value;
}

// Offsets are word indices, two words per sparse row. No singleton terms.
fn lookup(id: u32, term: u32) -> u32 {
    var lo = bank[id];
    var hi = bank[id + 1u];
    while lo < hi {
        let mid = lo + 2u * ((hi - lo) / 4u);
        let key = bank[mid];
        if key == term { return bank[mid + 1u]; }
        if key < term { lo = mid + 2u; } else { hi = mid; }
    }
    return 0u;
}

@compute @workgroup_size(8)
fn full(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let q = group.x * 24u;
    let out_at = group.x * 10u;
    var votes = vec3<u32>(680u);
    var support = 8u;
    for (var i = 0u; i < queries[q + 3u]; i++) {
        let row = lookup(queries[q + 4u + i], queries[q + 8u + lane]);
        let weight = min(32u, row >> 24u);
        votes += weight * (vec3<u32>(row, row >> 8u, row >> 16u) & vec3<u32>(255u));
        support += weight;
    }
    pooled[lane] = votes / vec3<u32>(support);
    var value = anchor_word(q, lane);
    workgroupBarrier();

    // Byte positions 15..21 are three little-endian u16 contributions.
    if lane >= 3u && lane <= 5u {
        var total = vec3<u32>(0u);
        for (var i = 0u; i < 8u; i++) { total += pooled[i]; }
        let addend = total / vec3<u32>(4u);
        if lane == 3u { value = (value & 0x00ffffffu) | (addend.x << 24u); }
        if lane == 4u { value = (addend.x >> 8u) | (addend.y << 8u) | (addend.z << 24u); }
        if lane == 5u { value = (value & 0xffffff00u) | (addend.z >> 8u); }
    }
    if lane < 2u { replies[out_at + lane] = queries[q + lane]; }
    replies[out_at + 2u + lane] = value;
}
