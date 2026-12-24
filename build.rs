// Emit a Win32 resource containing a multi-size, antialiased W mark.
use std::{env, fs, path::PathBuf};

fn sample(x: f64, y: f64) -> [u32; 4] {
    let dx = ((x - 0.5).abs() - 0.27).max(0.);
    let dy = ((y - 0.5).abs() - 0.27).max(0.);
    if dx * dx + dy * dy > 0.20 * 0.20 {
        return [0; 4];
    }
    let points = [
        (0.19, 0.31),
        (0.34, 0.70),
        (0.50, 0.40),
        (0.66, 0.70),
        (0.81, 0.31),
    ];
    for pair in points.windows(2) {
        let (ax, ay) = pair[0];
        let (u, v) = (pair[1].0 - ax, pair[1].1 - ay);
        let t = (((x - ax) * u + (y - ay) * v) / (u * u + v * v)).clamp(0., 1.);
        if (x - ax - t * u).powi(2) + (y - ay - t * v).powi(2) < 0.054 * 0.054 {
            return [255, 255, 255, 255];
        }
    }
    let t = (x + y) * 0.5;
    [
        210 + (30. * t) as u32,
        184 - (122. * t) as u32,
        10 + (62. * t) as u32,
        255,
    ]
}
fn bitmap(n: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    for v in [40, n, 2 * n, 0x00200001, 0, n * n * 4, 0, 0, 0, 0] {
        bytes.extend(v.to_le_bytes())
    }
    for y in (0..n).rev() {
        for x in 0..n {
            let mut pixel = [0; 4];
            for k in 0..16 {
                let at = |i, j| (4 * i + j) as f64 + 0.5;
                let color = sample(at(x, k % 4) / (4 * n) as f64, at(y, k / 4) / (4 * n) as f64);
                for i in 0..4 {
                    pixel[i] += color[i]
                }
            }
            let count = (pixel[3] / 255).max(1);
            bytes.extend(pixel[..3].iter().map(|v| (v / count) as u8));
            bytes.push((pixel[3] / 16) as u8);
        }
    }
    // The alpha channel supplies transparency, but icon DIBs still need an AND mask.
    bytes.resize(bytes.len() + (n * n.div_ceil(32) * 4) as usize, 0);
    bytes
}
fn resource(out: &mut Vec<u8>, kind: u32, id: u32, data: &[u8]) {
    let flags = if kind == 0 { 0 } else { 0x1030 };
    for v in [
        data.len() as u32,
        32,
        kind << 16 | 65535,
        id << 16 | 65535,
        0,
        flags,
        0,
        0,
    ] {
        out.extend(v.to_le_bytes())
    }
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut out = Vec::new();
    resource(&mut out, 0, 0, &[]);
    let sizes = [16, 20, 24, 32, 48, 64];
    let mut group = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    for (i, n) in sizes.into_iter().enumerate() {
        let data = bitmap(n);
        let id = i as u16 + 1;
        resource(&mut out, 3, id.into(), &data);
        group.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((data.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
    }
    resource(&mut out, 14, 101, &group);
    let res = dir.join("launcher.res");
    fs::write(&res, out).unwrap();
    let input = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
        let obj = dir.join("launcher.o");
        assert!(
            std::process::Command::new("windres")
                .arg(res)
                .arg(&obj)
                .status()
                .unwrap()
                .success()
        );
        obj
    } else {
        res
    };
    println!("cargo:rustc-link-arg={}", input.display());
}
