# Lega

**Lihat apa yang memenuhi disk kamu, lalu bersihkan dengan aman.**

Lega menampilkan isi folder sebagai kotak-kotak berwarna: makin besar kotaknya,
makin besar ukurannya. Dalam beberapa detik kamu bisa melihat file mana yang
paling memakan ruang, lalu memindahkannya ke Trash. Semuanya berjalan offline,
tanpa akun.

![Demo Lega](docs/demo.gif)

## Fitur

- **Pindai folder di background.** Progresnya terlihat langsung, bisa dibatalkan
  kapan saja, dan aplikasi tetap responsif.
- **Treemap.** Ukuran kotak sebanding dengan ukuran file. Klik folder untuk
  masuk, lalu pakai breadcrumb atau tombol "Naik" untuk kembali.
- **Warna per jenis file.** Video, gambar, audio, dokumen, arsip, dan kode
  masing-masing punya warna sendiri, lengkap dengan legenda dan porsinya.
- **Daftar.** Tampilan daftar yang diurutkan dari yang terbesar.
- **Pindahkan ke Trash dengan konfirmasi.** Tidak ada hapus permanen. Item yang
  dibuang bisa dikembalikan lewat Trash (di macOS "Put Back" juga berfungsi).
  Total ruang yang dibebaskan tampil di header.
- **File kembar.** Lega mencari file berukuran ≥ 1 MB yang isinya sama persis
  (memakai blake3) dan menunjukkan berapa banyak ruang yang bisa dihemat.
- **Mode Review.** Lega menampilkan file terbesar satu per satu, dan kamu tinggal
  memilih *Simpan* atau *Buang*. Pintasan: `S`/`→` untuk simpan, `B`/`⌫` untuk buang.
- **Tema dan bahasa.** Terang, gelap, atau ikut sistem; bahasa Indonesia atau
  English, atau ikut bahasa sistem. Buka lewat ⌘, atau tombol ⚙.

| Treemap | Konfirmasi |
| --- | --- |
| ![Treemap](docs/treemap.png) | ![Konfirmasi buang ke Trash](docs/konfirmasi.png) |
| **File kembar** | **Review** |
| ![File kembar](docs/duplikat.png) | ![Mode review](docs/review.png) |

## Unduh dan pasang (macOS)

1. Unduh `Lega-<versi>-macos-arm64.dmg` dari halaman **Releases**.
2. Buka dmg-nya, lalu seret **Lega** ke folder **Applications**.
3. Lega belum di-*notarize* oleh Apple, jadi saat pertama kali dibuka macOS akan
   menolaknya. Cara membukanya:
   - klik kanan **Lega** di Applications, pilih **Open**, lalu **Open** lagi, atau
   - buka **System Settings → Privacy & Security** dan klik **Open Anyway**, atau
   - jalankan di Terminal: `xattr -dr com.apple.quarantine /Applications/Lega.app`
4. Saat pertama kali membuang file, macOS akan bertanya apakah Lega boleh
   mengontrol Finder. Pilih **OK**. Izin ini dipakai supaya "Put Back" di Trash
   berfungsi.

Saat ini binary yang tersedia hanya untuk Mac Apple Silicon (arm64).

## Cara pakai

1. Klik **Pindai folder Home** (atau **Pilih folder lain…**) dan tunggu
   pemindaian selesai.
2. Arahkan kursor ke kotak untuk melihat nama dan ukurannya. Klik folder untuk
   masuk ke dalamnya.
3. Klik file (atau klik kanan folder) untuk memilihnya, lalu pilih
   **Pindahkan ke Trash**.
4. **Kosongkan Trash** supaya ruangnya benar-benar kembali. Lega sendiri tidak
   pernah menghapus permanen.

## Build dari source

Yang dibutuhkan: Rust (edisi 2024, toolchain stable terbaru) dan Xcode atau
Command Line Tools.

```sh
cargo run --release              # buka aplikasi
cargo run --release -- ~/Downloads   # langsung pindai folder tertentu
cargo test                       # unit test
./scripts/bundle-macos.sh        # buat dist/Lega.app dan dist/Lega-<versi>-macos-<arch>.dmg
```

GPUI dikunci di versi `0.3.0`. Shader Metal dikompilasi saat runtime (fitur
`runtime_shaders`), jadi build tidak memerlukan compiler `metal` dari Xcode
penuh.

## Cara kerjanya

- **Pemindaian** memakai [jwalk](https://crates.io/crates/jwalk) secara paralel.
  - Ukuran dihitung dari blok yang benar-benar terpakai di disk, bukan ukuran
    logis, jadi totalnya mendekati `du`.
  - Hardlink dan folder yang sama tidak dihitung dua kali (dicek lewat
    device + inode).
  - Symlink tidak diikuti.
  - Folder yang tidak bisa dibaca dilewati dan dicatat di panel "dilewati".
- **Treemap** memakai algoritma *squarified* supaya kotaknya mendekati persegi
  dan mudah dibaca.
- **Buang ke Trash** memakai [trash](https://crates.io/crates/trash). Di macOS
  prosesnya lewat Finder supaya "Put Back" tetap berfungsi, dan memakai
  NSFileManager kalau Finder gagal.
- **File kembar** dicari bertahap: dikelompokkan dulu menurut ukuran, lalu
  di-hash 64 KB pertamanya, dan terakhir di-hash seluruh isinya dengan
  [blake3](https://crates.io/crates/blake3).

## Pengaturan

Pengaturan disimpan di `~/Library/Application Support/lega/config.toml`:

```toml
theme = "system"     # system | light | dark
language = "system"  # system | id | en
```

Semua teks aplikasi ada di `locales/id.toml` dan `locales/en.toml`. Untuk
menambah atau mengubah teks, ubah kedua file itu; `cargo test` memastikan
keduanya punya key yang sama dan setiap key yang dipakai di kode ada.

## Batasan yang diketahui

- Binary untuk Windows dan Linux belum ada. Kodenya lintas platform, tetapi
  belum diuji di sana.
- App ini hanya ditandatangani ad-hoc dan belum di-notarize (lihat langkah
  pemasangan di atas).
- Clone APFS dan snapshot tidak terdeteksi, jadi file hasil clone dihitung penuh
  walaupun sebenarnya berbagi blok.
- jwalk sudah tidak aktif dikembangkan. Kalau nanti bermasalah, kandidat
  penggantinya adalah `dua-core`.

## Struktur proyek

```
src/
  main.rs           jendela, menu, entry point
  settings.rs       pengaturan (config.toml)
  theme.rs          palet warna terang dan gelap
  i18n.rs           bahasa dan makro t!()
  scan.rs           pemindaian, pohon ukuran, penghapusan dari pohon
  category.rs       jenis file berdasarkan ekstensi, beserta warnanya
  treemap.rs        algoritma squarified
  treemap_view.rs   render treemap
  cleanup.rs        pindahkan ke Trash
  duplicates.rs     pencarian file kembar
  app.rs            state dan tampilan utama
  app/              konfirmasi & Trash, file kembar, mode review, pengaturan
locales/            teks per bahasa (id.toml, en.toml)
packaging/macos/    Info.plist
scripts/            bundle-macos.sh
assets/             ikon
```
