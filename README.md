# BeatAI

Studio muzik (DAW) untuk Mac dan Windows, ditulis dalam Rust. Rupa kacanya dilukis terus oleh cip grafik.

## Status (versi 0.1.0)

- Mac (Apple silicon): diuji dalam tetingkap sebenar, 60 gambar sesaat, bunyi tidak putus.
- Windows 10/11: dibina dari Mac dan belum pernah dijalankan di PC Windows.
- Rakaman mikrofon belum diuji.
- Belum ada: fungsi AI, plugin VST/AU, eksport MP3, Mac Intel.
- Aplikasi belum ditandatangani secara rasmi, jadi Mac dan Windows memberi amaran kali pertama dibuka.

## Bina

| Untuk | Arahan | Hasil |
|---|---|---|
| Cuba cepat di Mac | `cargo run --release` | terus terbuka |
| Mac (Apple silicon) | `pack/make_mac.sh` | `dist/BeatAI.app` dan `dist/BeatAI-<versi>.dmg` |
| Windows 10/11 (x64), dibina dari Mac | `pack/make_windows.sh` | `dist/BeatAI-Setup-<versi>.exe` dan zip |

Untuk Windows, pasang dulu: `brew install zig makensis` dan `rustup target add x86_64-pc-windows-gnullvm`.
Nombor versi ada di satu tempat sahaja: `Cargo.toml`.

## Di mana apa

| Fail | Isinya |
|---|---|
| `src/song.rs` | data lagu: corak, klip, saluran, trek |
| `src/engine.rs`, `synth.rs`, `sounds.rs`, `dsp.rs` | enjin bunyi dan semua bunyi terbina |
| `src/plan.rs` | tukar lagu jadi senarai not yang enjin mainkan |
| `src/app.rs`, `ops.rs`, `input.rs` | keadaan aplikasi, arahan, tetikus dan papan kekunci |
| `src/playlist.rs`, `roll.rs`, `mixer.rs`, `panels.rs`, `menus.rs` | setiap paparan |
| `src/gfx/` | pelukis kaca, bentuk dan huruf |
| `src/files.rs`, `audio.rs`, `record.rs`, `io.rs` | simpan, import, eksport, rakam, peranti bunyi |
| `src/platform.rs` | apa yang berbeza antara Mac dan Windows |
| `pack/` | ikon dan skrip pembungkusan |
| `preview/index.html` | preview UI asal |

## Uji

- `cargo test` menguji enjin, data lagu dan fail.
- `cargo run --features drive -- --drive skrip.txt` menjalankan aplikasi tanpa tetingkap dari satu skrip (lihat `src/drive.rs`).
- `cargo run --features drive -- --live skrip.txt` mengukur kelancaran dalam tetingkap sebenar (lihat `src/puppet.rs`).
