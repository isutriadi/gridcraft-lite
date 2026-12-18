# GridCraft Lite untuk Raspberry Pi ARMv6

Catatan awal • 18 Desember 2026 • [Versi sebelum porting](https://github.com/isutriadi/gridcraft-lite/commit/d7a994a35de978f65b665c9e8f7a1f7e03bbe370)

## Keputusan bersama

- Sasaran minimum adalah Raspberry Pi ARMv6 dengan **RAM fisik 256 MB untuk seluruh sistem**. Ulangi pengujian pada 512 MB. Uji satu aplikasi aktif dahulu.
- Gunakan tampilan klasik seperti Office XP. Susun bilah menu, toolbar ringkas, area kerja dan bilah status. Utamakan pintasan keyboard, kontras dan kontrol yang tetap terbaca. Gunakan desain dan ikon orisinal.
- WordCraft dikerjakan lebih dahulu. GridCraft dan DeckCraft masih pada tahap pencatatan. Jangan menganggap ketiga aplikasi sudah mendukung ARMv6.
- Pertahankan fungsi dokumen yang penting. Tentukan pengurangan fitur dari hasil pengukuran. Angka penghematan RAM dan jumlah fitur yang pernah diusulkan masih perkiraan.

## Langkah pertama untuk GridCraft

1. Periksa `gridcraft-model`, `gridcraft-calc` dan `gridcraft-xlsx` tanpa GUI. Uji buka, ubah satu sel, hitung ulang, simpan salinan dan buka kembali.
2. Utamakan bilah rumus, navigasi keyboard, format rupiah, tanggal, SUM, referensi antarsel, filter dan area cetak. Periksa nilai serta rumus setelah simpan.
3. Uji tabel anggaran sintetis dengan 100, 1.000 dan 10.000 baris, termasuk sel kosong dan formula berantai. Pantau waktu hitung ulang dan memori saat menggulir.
4. Evaluasi penyimpanan sel terisi saja dan penggambaran baris yang terlihat. Ukur biaya grafik, DAX dan ekspor PDF secara terpisah.

## Rancangan teknis yang perlu diuji

Gunakan Raspberry Pi OS 32-bit dengan X11 ringan sebagai kandidat awal. Kompilasi silang dari PC dengan target Rust `arm-unknown-linux-gnueabihf` dan pustaka sistem dari Raspberry Pi OS ARMv6. Pastikan linker serta seluruh pustaka native cocok dengan ARMv6 dan VFP. Hindari asumsi ARMv7, NEON, ARM64 atau GPU modern. Periksa hasil dengan `file` dan `readelf -A`, lalu jalankan di perangkat asli.

Batasi cache dan pekerjaan latar belakang. Pisahkan fitur yang jarang digunakan bila terbukti bermanfaat. Pertahankan jalur build utama selama eksperimen. Jangan menimpa berkas sumber saat menguji konversi.

## Cara melanjutkan

Pada titik awal ini belum ada hasil build atau benchmark ARMv6. Periksa riwayat commit setelah versi acuan dan baca AGENTS.md. Catat setiap percobaan berikutnya dengan format di bawah. Gunakan dokumen uji sintetis tanpa data pribadi.

| Data | Yang dicatat |
|---|---|
| Versi | Tanggal, commit, perintah build, toolchain dan hasil |
| Perangkat | Model Pi, RAM, OS, alokasi GPU, resolusi, desktop dan swap |
| Beban | Dokumen, ukuran, operasi dan hasil pemeriksaan isi |
| Memori | MemAvailable sebelum dan saat uji, VmRSS, VmHWM, proses pembantu dan aktivitas swap |
| Respons | Waktu mulai, buka, edit dan simpan, minimal tiga pengulangan |
| Kesimpulan | Kegagalan, perubahan yang diukur dan langkah berikutnya |

Periksa `/proc/meminfo`, `/proc/<pid>/status` dan `vmstat 1`. Catat proses yang hidup bersamaan. Target minimum baru terverifikasi setelah alur utama berjalan pada Pi 256 MB tanpa kehilangan data, kehabisan memori atau ketergantungan pada swap yang terus aktif.

## Catatan terkait

- [wordcraft-lite](https://github.com/isutriadi/wordcraft-lite/blob/main/docs/PORTING-ARMv6.md)
- [gridcraft-lite](https://github.com/isutriadi/gridcraft-lite/blob/main/docs/PORTING-ARMv6.md)
- [deckcraft-lite](https://github.com/isutriadi/deckcraft-lite/blob/main/docs/PORTING-ARMv6.md)

## Hasil: penggambar OpenGL (glow)

18 Desember 2026. GUI memakai wgpu secara bawaan, yang butuh OpenGL ES 3 atau Vulkan; GPU Pi 1 hanya OpenGL ES 2.
Fitur Cargo `glow` mengganti penggambar ke OpenGL (egui_glow) tanpa mengubah antarmuka:

```sh
cargo build --release -p gridcraft --no-default-features --features glow
```

Diperiksa: `cargo check` dan `cargo clippy -D warnings` lolos untuk kedua fitur (`wgpu` bawaan dan `glow`) di x86_64;
GUI hasil build `glow` dibuka di PC dengan software GL (Mesa llvmpipe) dan memuat tabel 1.000 baris berformula.
Puncak RAM di PC x86_64 dengan software GL: sekitar 170 MB (100 baris) sampai 200 MB (10.000 baris).
Itu bukan angka Pi 1: penggambar software ikut memakan RAM dan pointer 64-bit lebih besar. Belum diuji di ARMv6.
