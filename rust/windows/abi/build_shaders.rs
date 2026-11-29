//! Compile fixed shaders once when building the Windows host, rather than on
//! the customer's first frame or when a capture device is recreated.
//!
//! Compiled DXBC blobs are cached on disk under a content-addressed SHA-256 key
//! so clean target directories and sibling worktrees skip redundant `D3DCompile`
//! calls whenever `color.hlsl`, compile flags, and `d3dcompiler_47.dll` match.
use std::path::Path;

#[cfg(any(windows, test))]
use std::{
    ffi::OsString,
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::UNIX_EPOCH,
};

#[cfg(any(windows, test))]
const SOURCE: &str = include_str!("src/shaders/color.hlsl");

#[cfg(any(windows, test))]
const CACHE_DIR_ENV: &str = "BUTTERPOLLO_SHADER_CACHE_DIR";

#[cfg(any(windows, test))]
const CACHE_SCHEMA_VERSION: &[u8] = b"rl-dxbc-v1\0";

#[cfg(any(windows, test))]
const ENTRIES: [(&str, &str); 41] = [
    ("vertex", "vs_5_0"),
    ("luma", "ps_5_0"),
    ("chroma", "ps_5_0"),
    ("pyro_y", "ps_5_0"),
    ("pyro_u", "ps_5_0"),
    ("pyro_v", "ps_5_0"),
    ("pyro_444", "ps_5_0"),
    ("yuv420_cs", "cs_5_0"),
    ("chroma_pack_cs", "cs_5_0"),
    ("chroma_pack_y", "ps_5_0"),
    ("chroma_pack_uv", "ps_5_0"),
    ("pyro_cs", "cs_5_0"),
    ("yuv420_focus_cs", "cs_5_0"),
    ("focus_map_cs", "cs_5_0"),
    // The couch menu's passes over its panel (docs/couch-menu-design.md
    // 6.2 and 6.3), the bodies above with `menu` set.
    ("yuv420_menu_cs", "cs_5_0"),
    ("chroma_pack_menu_cs", "cs_5_0"),
    ("pyro_menu_cs", "cs_5_0"),
    ("menu_luma", "ps_5_0"),
    ("menu_chroma", "ps_5_0"),
    ("menu_chroma_pack_y", "ps_5_0"),
    ("menu_chroma_pack_uv", "ps_5_0"),
    ("menu_pyro_y", "ps_5_0"),
    ("menu_pyro_u", "ps_5_0"),
    ("menu_pyro_v", "ps_5_0"),
    ("menu_pyro_444", "ps_5_0"),
    // NVENC's native 4:4:4 input (`gpu_color::Layout::Ayuv`, `Planes444`,
    // and `compute::OutputLayout::Ayuv`).
    ("yuv444_ayuv", "ps_5_0"),
    ("yuv444_planes", "ps_5_0"),
    ("menu_yuv444_ayuv", "ps_5_0"),
    ("menu_yuv444_planes", "ps_5_0"),
    ("yuv444_ayuv_cs", "cs_5_0"),
    ("yuv444_ayuv_menu_cs", "cs_5_0"),
    ("yuv444_ayuv_focus_cs", "cs_5_0"),
    ("yuv444_planes_cs", "cs_5_0"),
    ("yuv444_planes_menu_cs", "cs_5_0"),
    // HDR dynamic metadata statistics (`compute_hdr_stats.rs`).
    ("hdr_stats_clear_cs", "cs_5_0"),
    ("hdr_stats_cs", "cs_5_0"),
    // Frame Warp's thumbnail and HUD passes (`compute_frame_warp.rs`).
    ("frame_warp_thumb_cs", "cs_5_0"),
    ("frame_warp_hud_cs", "cs_5_0"),
    ("frame_warp_score_cs", "cs_5_0"),
    ("frame_warp_bits_cs", "cs_5_0"),
    // AMF video converter's HLG input (`amf::vpe`).
    ("hlg_scene_cs", "cs_5_0"),
];

#[cfg(all(windows, not(test)))]
pub fn compile(out: &Path) {
    use windows::Win32::Graphics::Direct3D::Fxc::D3DCOMPILE_OPTIMIZATION_LEVEL3;

    println!("cargo:rerun-if-changed=src/shaders/color.hlsl");
    println!("cargo:rerun-if-env-changed={CACHE_DIR_ENV}");
    let cache_dir = resolve_cache_dir();
    let compiler = d3dcompiler_identity();
    compile_entries(
        out,
        &ENTRIES,
        SOURCE.as_bytes(),
        D3DCOMPILE_OPTIMIZATION_LEVEL3,
        &compiler,
        cache_dir.as_deref(),
        d3d_compile,
    );
}

#[cfg(any(windows, test))]
fn compile_entries<F>(
    out: &Path,
    entries: &[(&str, &str)],
    source: &[u8],
    compile_flags: u32,
    compiler: &CompilerIdentity,
    cache_dir: Option<&Path>,
    compile_fn: F,
) where
    F: Fn(&str, &str) -> Vec<u8> + Sync,
{
    // Bound worker threads to available CPU parallelism so 41 simultaneous /O3
    // D3DCompile invocations do not thrash 4-core CI runners on a cold cache.
    // Each entry still compiles independently, byte for byte as before.
    let workers = entries
        .len()
        .min(
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(4),
        )
        .max(1);
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let compile_fn = &compile_fn;
            let next = &next;
            scope.spawn(move || {
                loop {
                    let idx = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(entry, target)) = entries.get(idx) else {
                        break;
                    };
                    compile_entry_cached(
                        out,
                        cache_dir,
                        source,
                        entry,
                        target,
                        compile_flags,
                        compiler,
                        || compile_fn(entry, target),
                    );
                }
            });
        }
    });
    write_shader_bindings(out, entries);
}

#[cfg(any(windows, test))]
fn write_shader_bindings(out: &Path, entries: &[(&str, &str)]) {
    let mut generated = String::from(
        "pub fn shader_bytecode(entry: &[u8], target: &[u8]) -> Option<&'static [u8]> {\nmatch (entry, target) {\n",
    );
    for &(entry, target) in entries {
        generated.push_str(&format!(
            "(b\"{entry}\\0\", b\"{target}\\0\") => Some(include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{entry}.dxbc\"))),\n",
        ));
    }
    generated.push_str("_ => None,\n}\n}\n");
    std::fs::write(out.join("shader_bytecode.rs"), generated).expect("write shader bindings");
}

#[cfg(any(windows, test))]
#[allow(clippy::too_many_arguments)]
fn compile_entry_cached<F>(
    out: &Path,
    cache_dir: Option<&Path>,
    source: &[u8],
    entry: &str,
    target: &str,
    compile_flags: u32,
    compiler: &CompilerIdentity,
    compile_fn: F,
) where
    F: FnOnce() -> Vec<u8>,
{
    let out_path = out.join(format!("{entry}.dxbc"));
    let cache_key =
        cache_dir.map(|_| shader_cache_key(source, entry, target, compile_flags, compiler));
    if let (Some(dir), Some(key)) = (cache_dir, cache_key.as_deref()) {
        let cached_path = cache_entry_path(dir, key, entry);
        if let Some(bytes) = try_read_cached(&cached_path) {
            std::fs::write(&out_path, bytes).expect("write compiled shader");
            return;
        }
    }
    let bytecode = compile_fn();
    if let (Some(dir), Some(key)) = (cache_dir, cache_key.as_deref()) {
        store_in_cache(dir, key, entry, &bytecode);
    }
    std::fs::write(&out_path, bytecode).expect("write compiled shader");
}

/// Compile `entry` for `target` into DXBC bytecode via `D3DCompile`.
#[cfg(all(windows, not(test)))]
fn d3d_compile(entry: &str, target: &str) -> Vec<u8> {
    use std::ffi::CString;
    use windows::{
        Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile},
        core::PCSTR,
    };
    let name = CString::new(entry).unwrap();
    let profile = CString::new(target).unwrap();
    unsafe {
        let mut code = None;
        let mut errors = None;
        if let Err(error) = D3DCompile(
            SOURCE.as_ptr().cast(),
            SOURCE.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(name.as_ptr().cast()),
            PCSTR(profile.as_ptr().cast()),
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        ) {
            let detail = errors
                .map(|blob| {
                    String::from_utf8_lossy(std::slice::from_raw_parts(
                        blob.GetBufferPointer().cast(),
                        blob.GetBufferSize(),
                    ))
                    .into_owned()
                })
                .unwrap_or_default();
            panic!("compile {entry}/{target}: {error}: {detail}");
        }
        let code = code.expect("shader compiler returned no bytecode");
        std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize())
            .to_vec()
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, Eq)]
enum CompilerIdentity {
    Metadata {
        len: u64,
        modified_after_epoch: bool,
        modified_secs: u64,
        modified_nanos: u32,
    },
    Unavailable,
}

#[cfg(any(windows, test))]
fn d3dcompiler_path() -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join("d3dcompiler_47.dll")
}

#[cfg(any(windows, test))]
fn d3dcompiler_identity() -> CompilerIdentity {
    compiler_identity_from_path(&d3dcompiler_path())
}

#[cfg(any(windows, test))]
fn compiler_identity_from_path(path: &Path) -> CompilerIdentity {
    let Ok(meta) = std::fs::metadata(path) else {
        return CompilerIdentity::Unavailable;
    };
    let Ok(modified) = meta.modified() else {
        return CompilerIdentity::Unavailable;
    };
    let (modified_after_epoch, duration) = match modified.duration_since(UNIX_EPOCH) {
        Ok(d) => (true, d),
        Err(err) => (false, err.duration()),
    };
    CompilerIdentity::Metadata {
        len: meta.len(),
        modified_after_epoch,
        modified_secs: duration.as_secs(),
        modified_nanos: duration.subsec_nanos(),
    }
}

#[cfg(any(windows, test))]
fn resolve_cache_dir() -> Option<PathBuf> {
    resolve_cache_dir_from(
        std::env::var_os(CACHE_DIR_ENV),
        std::env::var_os("LOCALAPPDATA"),
    )
}

#[cfg(any(windows, test))]
fn resolve_cache_dir_from(
    env_override: Option<OsString>,
    local_app_data: Option<OsString>,
) -> Option<PathBuf> {
    if let Some(raw) = env_override {
        if let Some(text) = raw.to_str() {
            let trimmed = text.trim();
            if trimmed == "0" || trimmed.eq_ignore_ascii_case("off") {
                return None;
            }
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        } else if !raw.is_empty() {
            return Some(PathBuf::from(raw));
        }
    }
    let local = local_app_data.filter(|v| !v.is_empty())?;
    Some(
        PathBuf::from(local)
            .join("ButterpolloRust")
            .join("shader-cache"),
    )
}

#[cfg(any(windows, test))]
fn cache_entry_path(cache_dir: &Path, hash_hex: &str, entry: &str) -> PathBuf {
    cache_dir.join(hash_hex).join(format!("{entry}.dxbc"))
}

#[cfg(any(windows, test))]
fn try_read_cached(path: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() { None } else { Some(bytes) }
}

#[cfg(any(windows, test))]
fn is_non_empty_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

#[cfg(any(windows, test))]
fn is_zero_byte_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == 0)
}

#[cfg(any(windows, test))]
fn next_temp_suffix() -> (u32, u64, u64) {
    static NEXT_THREAD_SEQ: AtomicU64 = AtomicU64::new(1);
    static NEXT_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    thread_local! {
        static THREAD_SEQ: u64 = NEXT_THREAD_SEQ.fetch_add(1, Ordering::Relaxed);
    }
    let pid = std::process::id();
    let tid = THREAD_SEQ.with(|seq| *seq);
    let counter = NEXT_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    (pid, tid, counter)
}

/// Atomically publish `bytecode` to `<cache_dir>/<hash_hex>/<entry>.dxbc`.
/// Any cache I/O failure is ignored so the build falls back cleanly to `OUT_DIR`.
#[cfg(any(windows, test))]
fn store_in_cache(cache_dir: &Path, hash_hex: &str, entry: &str, bytecode: &[u8]) {
    if bytecode.is_empty() {
        return;
    }
    let entry_dir = cache_dir.join(hash_hex);
    if std::fs::create_dir_all(&entry_dir).is_err() {
        return;
    }
    let cached_path = entry_dir.join(format!("{entry}.dxbc"));
    let (pid, tid, counter) = next_temp_suffix();
    let tmp_path = entry_dir.join(format!("{entry}.{pid}.{tid}.{counter}.tmp"));

    let wrote = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp_path)
        .and_then(|mut file| file.write_all(bytecode).and_then(|()| file.flush()));
    if wrote.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        return;
    }

    if std::fs::rename(&tmp_path, &cached_path).is_err() {
        if !is_non_empty_file(&cached_path)
            && is_zero_byte_file(&cached_path)
            && std::fs::remove_file(&cached_path).is_ok()
        {
            let _ = std::fs::rename(&tmp_path, &cached_path);
        }
        let _ = std::fs::remove_file(&tmp_path);
    }
}

#[cfg(any(windows, test))]
fn hash_field(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update(&(bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

#[cfg(any(windows, test))]
fn shader_cache_key(
    source: &[u8],
    entry: &str,
    target: &str,
    compile_flags: u32,
    compiler: &CompilerIdentity,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(CACHE_SCHEMA_VERSION);
    hash_field(&mut hasher, source);
    hash_field(&mut hasher, entry.as_bytes());
    hash_field(&mut hasher, target.as_bytes());
    hasher.update(&compile_flags.to_le_bytes());
    match compiler {
        CompilerIdentity::Metadata {
            len,
            modified_after_epoch,
            modified_secs,
            modified_nanos,
        } => {
            hasher.update(&[1]);
            hasher.update(&len.to_le_bytes());
            hasher.update(&[u8::from(*modified_after_epoch)]);
            hasher.update(&modified_secs.to_le_bytes());
            hasher.update(&modified_nanos.to_le_bytes());
        }
        CompilerIdentity::Unavailable => {
            hasher.update(&[0]);
            hasher.update(b"d3dcompiler_47-unavailable");
        }
    }
    hex_encode(&hasher.finalize())
}

/// Pure-Rust FIPS 180-4 SHA-256 hasher (zero external dependencies).
#[cfg(any(windows, test))]
#[derive(Clone)]
struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

#[cfg(any(windows, test))]
impl Sha256 {
    const H0: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    fn new() -> Self {
        Self {
            state: Self::H0,
            buf: [0; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len = self
            .total_len
            .checked_add(data.len() as u64)
            .expect("sha256 input length overflow");
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                Self::compress(&mut self.state, &self.buf);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let block: &[u8; 64] = data[..64].try_into().unwrap();
            Self::compress(&mut self.state, block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = self
            .total_len
            .checked_mul(8)
            .expect("sha256 bit length overflow");
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            Self::compress(&mut self.state, &self.buf);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        Self::compress(&mut self.state, &self.buf);

        let mut out = [0u8; 32];
        for (chunk, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *chunk = word.to_be_bytes();
        }
        out
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (slot, &chunk) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *slot = u32::from_be_bytes(chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for (&k, &word) in Self::K.iter().zip(&w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        for (slot, delta) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(delta);
        }
    }
}

#[cfg(any(windows, test))]
fn hex_encode(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(any(not(windows), test))]
fn write_fallback_bindings(out: &Path) {
    // Non-Windows cross builds keep the existing runtime compiler fallback.
    std::fs::write(
        out.join("shader_bytecode.rs"),
        "pub fn shader_bytecode(_: &[u8], _: &[u8]) -> Option<&'static [u8]> { None }\n",
    )
    .expect("write cross-build shader fallback");
}

#[cfg(not(windows))]
pub fn compile(out: &Path) {
    write_fallback_bindings(out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "butterpollo-shader-cache-test-{label}-{}-{id}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create test temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn sha256_hex(data: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(data);
        hex_encode(&h.finalize())
    }

    #[test]
    fn sha256_matches_fips_180_4_test_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // 56-byte input exercises the two-block padding path (`buf_len > 56`).
        let multi_block = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        let expected_multi = "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1";
        assert_eq!(sha256_hex(multi_block), expected_multi);

        // 112-byte multi-block FIPS vector.
        let long_vec = b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu";
        let expected_long = "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1";
        assert_eq!(sha256_hex(long_vec), expected_long);

        // Streaming updates across arbitrary chunk boundaries match single-shot hashing.
        for chunk_size in [1, 3, 7, 16, 63, 64] {
            let mut streamed = Sha256::new();
            for chunk in long_vec.chunks(chunk_size) {
                streamed.update(chunk);
            }
            assert_eq!(hex_encode(&streamed.finalize()), expected_long);
        }
    }

    #[test]
    fn cache_key_varies_with_every_input_and_handles_missing_compiler() {
        let base_compiler = CompilerIdentity::Metadata {
            len: 4_567_890,
            modified_after_epoch: true,
            modified_secs: 1_700_000_000,
            modified_nanos: 123_456_789,
        };
        let flags = 1u32 << 15; // D3DCOMPILE_OPTIMIZATION_LEVEL3
        let base = shader_cache_key(
            b"float4 main() : SV_Target { return 0; }",
            "luma",
            "ps_5_0",
            flags,
            &base_compiler,
        );
        assert_eq!(base.len(), 64);

        assert_ne!(
            base,
            shader_cache_key(
                b"float4 main() : SV_Target { return 1; }",
                "luma",
                "ps_5_0",
                flags,
                &base_compiler
            )
        );
        assert_ne!(
            base,
            shader_cache_key(
                b"float4 main() : SV_Target { return 0; }",
                "chroma",
                "ps_5_0",
                flags,
                &base_compiler
            )
        );
        assert_ne!(
            base,
            shader_cache_key(
                b"float4 main() : SV_Target { return 0; }",
                "luma",
                "cs_5_0",
                flags,
                &base_compiler
            )
        );
        assert_ne!(
            base,
            shader_cache_key(
                b"float4 main() : SV_Target { return 0; }",
                "luma",
                "ps_5_0",
                0,
                &base_compiler
            )
        );
        assert_ne!(
            base,
            shader_cache_key(
                b"float4 main() : SV_Target { return 0; }",
                "luma",
                "ps_5_0",
                flags,
                &CompilerIdentity::Metadata {
                    len: 4_567_891,
                    modified_after_epoch: true,
                    modified_secs: 1_700_000_000,
                    modified_nanos: 123_456_789,
                },
            )
        );
        assert_ne!(
            base,
            shader_cache_key(
                b"float4 main() : SV_Target { return 0; }",
                "luma",
                "ps_5_0",
                flags,
                &CompilerIdentity::Metadata {
                    len: 4_567_890,
                    modified_after_epoch: true,
                    modified_secs: 1_700_000_001,
                    modified_nanos: 123_456_789,
                },
            )
        );
        assert_ne!(
            base,
            shader_cache_key(
                b"float4 main() : SV_Target { return 0; }",
                "luma",
                "ps_5_0",
                flags,
                &CompilerIdentity::Unavailable,
            )
        );

        let missing = TempDir::new("missing-dll").path().join("nope.dll");
        assert_eq!(
            compiler_identity_from_path(&missing),
            CompilerIdentity::Unavailable
        );

        // Live probe on the host never panics.
        let _ = d3dcompiler_identity();
    }

    #[test]
    fn cache_dir_resolution_supports_explicit_default_and_disable_values() {
        let local = Some(OsString::from(r"C:\Users\dev\AppData\Local"));
        assert_eq!(
            resolve_cache_dir_from(None, local.clone()),
            Some(
                PathBuf::from(r"C:\Users\dev\AppData\Local")
                    .join("ButterpolloRust")
                    .join("shader-cache")
            )
        );
        assert_eq!(
            resolve_cache_dir_from(
                Some(OsString::from(r"V:\rl-target-pool\shader-cache")),
                local.clone()
            ),
            Some(PathBuf::from(r"V:\rl-target-pool\shader-cache"))
        );
        for disabled in ["0", "off", "OFF", "Off", "  off  ", " 0 "] {
            assert_eq!(
                resolve_cache_dir_from(Some(OsString::from(disabled)), local.clone()),
                None,
                "expected {disabled:?} to disable cache"
            );
        }
        assert_eq!(
            resolve_cache_dir_from(Some(OsString::from("   ")), local),
            Some(
                PathBuf::from(r"C:\Users\dev\AppData\Local")
                    .join("ButterpolloRust")
                    .join("shader-cache")
            )
        );
        assert_eq!(resolve_cache_dir_from(None, None), None);
        let _ = resolve_cache_dir();
    }

    #[test]
    fn cache_miss_populates_and_cache_hit_is_byte_for_byte_identical() {
        let root = TempDir::new("hit-miss");
        let cache_dir = root.path().join("cache");
        let out_cold = root.path().join("out-cold");
        let out_warm = root.path().join("out-warm");
        std::fs::create_dir_all(&out_cold).unwrap();
        std::fs::create_dir_all(&out_warm).unwrap();

        let entries = [
            ("vertex", "vs_5_0"),
            ("luma", "ps_5_0"),
            ("yuv420_cs", "cs_5_0"),
        ];
        let compiler = CompilerIdentity::Unavailable;
        let compile_calls = AtomicUsize::new(0);
        let fake_compile = |entry: &str, target: &str| {
            compile_calls.fetch_add(1, Ordering::Relaxed);
            format!("DXBC:{entry}:{target}").into_bytes()
        };

        // Cold run: compiles all entries and populates cache.
        compile_entries(
            &out_cold,
            &entries,
            SOURCE.as_bytes(),
            1 << 15,
            &compiler,
            Some(&cache_dir),
            fake_compile,
        );
        assert_eq!(compile_calls.load(Ordering::Relaxed), entries.len());

        // Warm run into a brand new OUT_DIR: zero compiler invocations, identical output.
        compile_entries(
            &out_warm,
            &entries,
            SOURCE.as_bytes(),
            1 << 15,
            &compiler,
            Some(&cache_dir),
            |entry, target| panic!("unexpected compile on warm cache hit: {entry}/{target}"),
        );

        for (entry, _) in entries {
            let cold_bytes = std::fs::read(out_cold.join(format!("{entry}.dxbc"))).unwrap();
            let warm_bytes = std::fs::read(out_warm.join(format!("{entry}.dxbc"))).unwrap();
            assert_eq!(cold_bytes, warm_bytes);
            assert!(!cold_bytes.is_empty());
        }
        assert_eq!(
            std::fs::read_to_string(out_cold.join("shader_bytecode.rs")).unwrap(),
            std::fs::read_to_string(out_warm.join("shader_bytecode.rs")).unwrap(),
        );

        // No stray .tmp files left anywhere in the cache directory.
        for dir_entry in std::fs::read_dir(&cache_dir).unwrap() {
            let sub = dir_entry.unwrap().path();
            for file in std::fs::read_dir(&sub).unwrap() {
                let name = file.unwrap().file_name().to_string_lossy().into_owned();
                assert!(
                    !name.ends_with(".tmp"),
                    "stray temp file left behind: {name}"
                );
            }
        }
    }

    #[test]
    fn disabled_cache_bypasses_disk_and_always_compiles() {
        let root = TempDir::new("bypass");
        let out = root.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let compiler = CompilerIdentity::Unavailable;

        let disabled_zero = resolve_cache_dir_from(Some(OsString::from("0")), None);
        let disabled_off = resolve_cache_dir_from(Some(OsString::from("OFF")), None);
        assert!(disabled_zero.is_none());
        assert!(disabled_off.is_none());

        let calls = AtomicUsize::new(0);
        for cache_dir in [disabled_zero, disabled_off] {
            compile_entry_cached(
                &out,
                cache_dir.as_deref(),
                b"hlsl",
                "vertex",
                "vs_5_0",
                1 << 15,
                &compiler,
                || {
                    let n = calls.fetch_add(1, Ordering::Relaxed);
                    format!("DXBC-run-{n}").into_bytes()
                },
            );
        }
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(
            std::fs::read(out.join("vertex.dxbc")).unwrap(),
            b"DXBC-run-1"
        );
    }

    #[test]
    fn zero_byte_cache_entry_recovers_and_repairs_cache() {
        let root = TempDir::new("zero-byte");
        let cache_dir = root.path().join("cache");
        let out_first = root.path().join("out-1");
        let out_second = root.path().join("out-2");
        std::fs::create_dir_all(&out_first).unwrap();
        std::fs::create_dir_all(&out_second).unwrap();

        let compiler = CompilerIdentity::Unavailable;
        let key = shader_cache_key(b"hlsl", "luma", "ps_5_0", 1 << 15, &compiler);
        let cached_path = cache_entry_path(&cache_dir, &key, "luma");
        std::fs::create_dir_all(cached_path.parent().unwrap()).unwrap();
        std::fs::write(&cached_path, b"").unwrap();
        assert_eq!(std::fs::metadata(&cached_path).unwrap().len(), 0);

        let calls = AtomicUsize::new(0);
        compile_entry_cached(
            &out_first,
            Some(&cache_dir),
            b"hlsl",
            "luma",
            "ps_5_0",
            1 << 15,
            &compiler,
            || {
                calls.fetch_add(1, Ordering::Relaxed);
                b"DXBC-recovered".to_vec()
            },
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            std::fs::read(out_first.join("luma.dxbc")).unwrap(),
            b"DXBC-recovered"
        );
        assert_eq!(std::fs::read(&cached_path).unwrap(), b"DXBC-recovered");

        // Next run hits the repaired cache entry without recompiling.
        compile_entry_cached(
            &out_second,
            Some(&cache_dir),
            b"hlsl",
            "luma",
            "ps_5_0",
            1 << 15,
            &compiler,
            || panic!("repaired cache entry should have been reused"),
        );
        assert_eq!(
            std::fs::read(out_second.join("luma.dxbc")).unwrap(),
            b"DXBC-recovered"
        );
    }

    #[test]
    fn unwritable_cache_path_falls_back_to_out_dir_without_failing() {
        let root = TempDir::new("unwritable");
        // A regular file where the cache directory should be causes `create_dir_all`
        // to fail reliably on Windows and Unix regardless of privileges.
        let blocked_cache = root.path().join("not-a-dir");
        std::fs::write(&blocked_cache, b"blocker").unwrap();
        let out = root.path().join("out");
        std::fs::create_dir_all(&out).unwrap();

        compile_entry_cached(
            &out,
            Some(&blocked_cache),
            b"hlsl",
            "chroma",
            "ps_5_0",
            1 << 15,
            &CompilerIdentity::Unavailable,
            || b"DXBC-direct".to_vec(),
        );
        assert_eq!(
            std::fs::read(out.join("chroma.dxbc")).unwrap(),
            b"DXBC-direct"
        );
    }

    #[test]
    fn concurrent_publishers_converge_without_leaking_temp_files() {
        let root = TempDir::new("concurrent");
        let cache_dir = root.path().join("cache");
        let compiler = CompilerIdentity::Unavailable;
        let expected = b"DXBC-concurrent-payload".to_vec();

        std::thread::scope(|scope| {
            for worker in 0..8 {
                let out = root.path().join(format!("out-{worker}"));
                std::fs::create_dir_all(&out).unwrap();
                let cache_dir = &cache_dir;
                let compiler = &compiler;
                let expected = &expected;
                scope.spawn(move || {
                    compile_entry_cached(
                        &out,
                        Some(cache_dir),
                        b"hlsl",
                        "yuv420_cs",
                        "cs_5_0",
                        1 << 15,
                        compiler,
                        || expected.clone(),
                    );
                    assert_eq!(
                        std::fs::read(out.join("yuv420_cs.dxbc")).unwrap(),
                        *expected
                    );
                });
            }
        });

        let key = shader_cache_key(b"hlsl", "yuv420_cs", "cs_5_0", 1 << 15, &compiler);
        let entry_dir = cache_dir.join(&key);
        assert_eq!(
            std::fs::read(entry_dir.join("yuv420_cs.dxbc")).unwrap(),
            expected
        );
        let leftover: Vec<_> = std::fs::read_dir(&entry_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftover.is_empty(), "leftover temp files: {leftover:?}");
    }

    #[test]
    fn non_windows_fallback_writes_runtime_stub_and_entries_are_unique() {
        let root = TempDir::new("fallback");
        write_fallback_bindings(root.path());
        assert_eq!(
            std::fs::read_to_string(root.path().join("shader_bytecode.rs")).unwrap(),
            "pub fn shader_bytecode(_: &[u8], _: &[u8]) -> Option<&'static [u8]> { None }\n"
        );

        let names: HashSet<&str> = ENTRIES.iter().map(|(entry, _)| *entry).collect();
        assert_eq!(names.len(), ENTRIES.len());
        assert!(!SOURCE.is_empty());
    }
}
