![Aksera](assets/branding/aksera-long-4-terang-transparan-960.png)

# Aksera 0.9.1

Editor proyek font Windows yang bekerja offline, dibuat dengan Rust dan egui.

Situs web: https://finarfin12.github.io/aksera/ Bahasa Indonesia dan Inggris bisa diganti lewat Tampilan > Bahasa tanpa restart. Saat pertama dibuka, bahasa mengikuti Windows; bahasa selain Indonesia memakai Inggris.

## Unduh

Ambil rilis Windows 10/11 (x64) di [GitHub Releases](https://github.com/Finarfin12/aksera/releases/latest):

- **Pemasang (`Aksera_0.6.4_x64-setup.exe`):** pasang per akun ke `%LOCALAPPDATA%\Programs\Aksera` tanpa hak administrator, menambah pintasan Start Menu (dan pintasan desktop bila dicentang), serta mendukung Bahasa Indonesia dan Inggris.
- **ZIP portabel (`Aksera_0.6.4_x64-portable.zip`):** ekstrak di mana saja lalu jalankan `aksera.exe` (`aksera-mcp.exe` hanya dibutuhkan untuk menyambung Claude Desktop atau Codex). Tidak perlu dipasang dan tidak perlu hak administrator.

### Cek SHA-256

Setiap rilis menyertakan `SHA256SUMS.txt`. Periksa hash berkas yang diunduh lewat PowerShell sebelum dijalankan:

```powershell
Get-FileHash .\Aksera_0.6.4_x64-setup.exe -Algorithm SHA256
```

Cocokkan hasilnya dengan baris yang sesuai di `SHA256SUMS.txt`.

### Peringatan Windows SmartScreen

Berkas aplikasi belum ditandatangani, sehingga Windows SmartScreen dapat menampilkan peringatan saat pertama dibuka. Setelah memastikan SHA-256 cocok, pilih **More info** lalu **Run anyway**.

### Mencopot pemasangan

Buka **Pengaturan Windows > Aplikasi > Aplikasi terpasang**, pilih **Aksera**, lalu klik **Copot pemasangan**. Pencopot akan membersihkan sisa font uji sementara (`aksera.exe --uninstall-cleanup`) dan menanyakan apakah pengaturan, riwayat, serta kunci API di `%APPDATA%\Aksera` dan Windows Credential Manager juga ingin dihapus (pilihan awal Tidak). Folder proyek font tetap aman.

## Pembaruan

- Buka **Pengaturan > Pembaruan** (atau tekan `Ctrl+K` lalu pilih **Periksa pembaruan**) untuk memeriksa rilis stabil terbaru di GitHub.
- **Privasi:** pemeriksaan otomatis saat aplikasi dibuka mati sejak awal (`Periksa otomatis saat dibuka`). Saat memeriksa manual atau mengaktifkan pemeriksaan otomatis, Aksera hanya mengirim satu permintaan ke API publik GitHub Releases (`Finarfin12/aksera`) tanpa cookie, tanpa ID pengguna, dan tanpa telemetri.
- **Verifikasi dan pemasangan:** unduhan dibatasi hanya ke URL rilis resmi `Finarfin12/aksera` (wajib HTTPS, maksimal 5 pengalihan, maksimal 200 MB) dan diverifikasi terhadap `SHA256SUMS.txt` di folder sementara sebelum dipindah ke folder Unduhan. Pada versi terpasang, Aksera menanyakan simpan bila ada perubahan yang belum disimpan, menjalankan pemasang, lalu menutup diri. Pada versi portabel, Aksera membuka Explorer ke berkas ZIP agar diekstrak ke folder baru tanpa menghapus pengaturan dan kunci API.

## Alur kerja

- Buat proyek atau buka folder UFO lewat dialog Windows. Edit glyph lalu simpan dari menu Proyek. Penyimpanan menyiapkan salinan dan membacanya kembali sebelum mengganti tujuan; perubahan dari luar ditolak. Jurnal pemulihan mengembalikan proyek lengkap sebelumnya bila proses terputus. Salinan pemulihan terpisah diperbarui setelah 60 detik pekerjaan belum disimpan.
- Cari, tambah, hapus, dan jelajahi glyph Latin Eropa Barat. Gambar kontur kubik memakai pena, kotak, dan elips; geser titik dan gagang, tambah titik, gunakan snap, ubah bentuk dan atur spasi. Riwayat undo terpisah per glyph; operasi proyek juga bisa di-undo.
- Pakai komponen yang mengikuti perubahan glyph sumber. Pilih glyph dasar dan aksen untuk membuat huruf beraksen. Mode Pro menyediakan ganti nama massal. Penghapusan glyph yang dirujuk dan rujukan melingkar ditolak.
- Mode Mudah menyembunyikan pengaturan lanjutan. Mode Pro menampilkan snap, posisi komponen, ganti nama massal, dan Info font lanjutan. Pergantian mode menjaga proyek dan riwayat.
- Tur dari Bantuan memakai proyek latihan terpisah. Lima langkah mencakup navigasi, o dengan kontur berlawanan, v tertutup, tengahkan, dan pilihan mode. Esc menjeda; Pelajaran menyediakan lanjut dan mulai ulang. Langkah maju sendiri hanya setelah ada pekerjaan baru; langkah yang syaratnya sudah terpenuhi menampilkan "Sudah selesai" dan menunggu Lanjut.
- Ctrl+K mencari perintah dalam kedua bahasa. F1 menjelaskan alat yang sedang ditunjuk. Tab Info font mengatur nama, keluarga, gaya, versi, hak cipta dan metrik. Pro menambah bobot OS/2, metrik hhea dan rentang gasp terakhir.
- Ruang kerja memakai tata letak khusus font: bilah menu (Proyek, Sunting, Glyph, Tampilan, Jendela, Bantuan), bilah opsi yang mengikuti alat aktif, bilah alat vertikal, tab dokumen, penggaris dalam satuan font, panel samping di kanan yang bisa diubah lebarnya, dan bilah status. Bilah status menampilkan satu pesan: hasil aksi selama 5 detik, galat sampai aksi berikutnya, selain itu petunjuk alat. Saat Ikhtisar font aktif, panel samping menampilkan Glyph terpilih. Ruang kerja Gambar dan Info font berganti dari bilah menu tanpa kehilangan tab, pilihan atau riwayat undo. Tab Ikhtisar font tetap ada, ditambah satu tab per glyph yang dibuka, maksimal 12; tab tidak aktif tertua ditutup lebih dulu.
- **Ruang kerja Spasi (`Ctrl+2`) dan pratinjau teks:** berpindah antara Gambar (`Ctrl+1`), Spasi (`Ctrl+2`), dan Info font (`Ctrl+3`) tanpa kehilangan state. Seret tepi sidebearing atau pasangan kerning, geser dengan `Alt+←/→` (±10) dan `Alt+Shift+←/→` (±1), serta nyalakan/matikan kerning. Glyph kosong atau belum ada tampil sebagai huruf abu-abu samar (lebar maju 0,5 em; `·` bila tak didukung font UI) di bawah label kecil Pratinjau. Pita pratinjau 120 px tampil di bawah ruang kerja Gambar (atur lewat menu Jendela).
- **Kelompok kerning dan alat Otomatis:** `kerning.plist` dan `groups.plist` UFO 3 (`public.kern1/2`) menjaga kelompok non-kerning, membatasi satu kelompok per sisi, memvalidasi ±UPM, serta menyediakan Audit pengecualian (Pro), Spasi otomatis, dan Kerning ke jarak dengan undo kronologis tingkat font.
- **Periksa & Rapikan (`F7`), Peta tebal (Pro), dan Penghapus bentuk (Pro):** cek langsung C1–C9 dengan perbaikan satu klik, Perbaiki semua (satu langkah undo), Abaikan per glyph tersimpan di UFO `com.aksera.check.ignore`, pemindaian bertahap untuk font di atas 2.000 glyph, titik merah galat di kartu glyph, hitungan `⛔/⚠` yang bisa diklik di bilah status, operasi boolean memakai `linesweeper 0.5.0` (MIT OR Apache-2.0), Rapikan otomatis, pratinjau Sederhanakan, Seimbangkan gagang, Harmonisasi, Ketegangan, Peta tebal (acuan `n`/`H`), dan Penghapus bentuk bebas (`Shift+E`).
- **Dock Gaya, alat gambar bebas, dan jiplak sketsa:** terapkan Tebalkan/Tipiskan (sidebearing tetap), Miringkan, Lebarkan/Sempitkan, Bulatkan sudut, Outline, Bayangan, Ink trap, dan Goresan jadi bentuk dengan pratinjau kanvas/dock dan satu langkah undo; gambar dengan Pensil (`N`), Kuas batang (`B`, dengan "Ambil dari Ukur"), Pisau (`K`), dan Penggaris (`G` untuk garis bantu UFO 3); impor sketsa PNG/JPG ke `images/` UFO dan jalankan Jiplak otomatis.
- Tur mencakup langkah "Ketik kata di pratinjau", dan Bantuan › Pelajaran menambahkan kartu pelajaran Spasi, Periksa/Rapikan, dan Gaya/Sketsa.
- Buka Pengaturan dengan Ctrl+, untuk mengatur Umum, Tampilan, Menyimpan, Kanvas, Pintasan (Pro), dan AI. Perubahan langsung disimpan ke `settings.json`; berkas rusak dicadangkan otomatis. Data aplikasi `FontEditor` yang sudah ada dipindahkan dengan aman ke `Aksera` saat pertama dijalankan.
- **Panel Agent (`0.9.0`, `Ctrl+J`):** panel samping yang dibuka dari rail kiri dan memakai mesin AI pilihan di **Pengaturan › AI**. Ketik `@` untuk menyebut glyph, kategori, atau grup kerning, dan `/` untuk salah satu dari enam skill (`/cek-kualitas`, `/rapikan-spasi`, `/kerning-pasangan`, `/ubah-gaya`, `/buat-glyph`, `/paket-rilis`). Sejak `0.9.1` panel ini juga bisa menggambar: minta glyph baru atau gambar ulang dengan kalimat sendiri, atau mulai dengan `/buat-glyph`, lalu AI membaca glyph terkait untuk mengikuti tebal goresannya. Garis bentuk yang rusak (terbuka, bersilangan, ganda, atau kosong) ditolak, dan glyph yang tersusun dari komponen tidak diubah. Anggap hasilnya draf awal, lalu rapikan di kanvas. **Tanya** hanya membaca font. **Agent** bekerja pada salinan terpisah: font tidak disentuh selama berjalan, **Hentikan** atau galat tidak meninggalkan perubahan, dan satu giliran menjadi satu langkah Undo. Dengan **Konfirmasi** Anda menekan **Terapkan** dulu; **Otomatis** perlu Pro. Mulai `0.10.0`, yang belum terbit, satu giliran memuat sampai 24 langkah di **Agent** dan 8 di **Tanya**, panel menampilkan langkah yang sedang berjalan, dan giliran yang mengulang panggilan sama tiga kali dengan hasil sama akan berhenti. Pekerjaan yang terpotong karena itu atau karena batas langkah disimpan untuk Anda periksa, dan selalu menunggu **Terapkan** atau **Buang**, juga dalam mode **Otomatis**. Hasil ditolak bila font berubah di tengah jalan. Masih mulai `0.10.0`, bila giliran **Agent** yang selesai mengubah bentuk, lebar, atau kerning, Aksera menggambar lembar sebelum dan sesudah, lalu meminta AI yang sama memeriksanya satu kali dan memperbaiki yang jelas salah. **Gambar glyph yang berubah dikirim ke penyedia AI yang Anda pilih**, bersama teks permintaannya. Perubahan dari pemeriksaan hanya dipertahankan bila skor cek font tidak turun; bila turun, gagal, atau langkahnya habis, hasil kembali persis seperti sebelum diperiksa. Sakelar **Periksa hasil dengan gambar** di menu pengaturan panel menyala sejak awal dan bisa dimatikan. Fitur ini perlu AI yang membaca gambar (model API dengan masukan gambar, atau perintah bawaan CLI Claude Code dan Codex); dengan mesin lain balasan menyebut gambar tidak diperiksa, dan pemeriksaan juga dilewati bila batas token sesi sudah tercapai. Tiap balasan memuat ringkasan kerja, skor cek font sebelum dan sesudah (dihitung lokal), hal yang perlu perhatian, durasi dan token, beserta tombol **Tampilkan** dan **Batalkan perubahan**. Obrolan hanya di memori dan tidak pernah ditulis ke berkas font.
- **AI & MCP (mati sampai dinyalakan):** secara bawaan Aksera bekerja penuh tanpa internet tanpa pipa, port, atau koneksi keluar. Nyalakan AI di **Pengaturan › AI** untuk:
  - **Menyambung Claude Desktop, Claude Code, atau Codex lewat MCP:** pilih tingkat izin AI luar (Baca saja, Baca dan ubah tanya dulu, atau Tanpa tanya di Pro) lalu klik tombol pasang untuk Claude Desktop, Claude Code, atau Codex, atau salin potongan konfigurasi siap pakai yang mengarah ke `aksera-mcp.exe`. Komunikasi memakai pipa bernama Windows lokal (`\\.\pipe\aksera-mcp-<akun>`) dengan token acak per sesi.
  - **Memakai mesin AI dalam aplikasi:** tambah penyedia dengan kunci API sendiri (format Anthropic, OpenAI / kompatibel, atau Gemini; kunci disimpan di Windows Credential Manager dan tidak pernah ditulis ke pengaturan, proyek, atau log; daftar model diambil langsung dari endpoint penyedia) atau deteksi CLI langganan yang terpasang (`claude`, `codex`, `gemini`, atau CLI lain).
  - **Apa yang dikirim:** hanya ringkasan font, data glyph/spasi, temuan periksa, atau gambar pratinjau PNG (`render_glyph`/`render_text`) yang dibutuhkan untuk permintaan Anda di `Ctrl+K`, **Bantuan › Tanya**, **Periksa › Jelaskan**, atau **Spasi › Minta pendapat**. Aksi ubah menampilkan kartu izin sebelum/sesudah (`[Izinkan]` / `[Tolak]`), dicatat di **Jendela › Aktivitas AI**, dan digabung menjadi satu langkah undo `"AI: ..."`. Tersedia juga alat `run_checks` (dengan cursor), `fix_findings`, `transform_glyphs`, dan `create_glyph` (tanpa alat hapus glyph).
- **Impor SVG & Buka Font (`0.6.3`):**
  - **SVG ke glyph aktif:** **Proyek › Impor SVG ke glyph aktif...** (`Ctrl+K`, atau tarik-lepas `.svg`) meratakan transformasi dan kelompok secara luring lewat `usvg 0.45.1`, mengubah `evenodd`, busur, dan kuadrat ke kontur kubik sesuai C2, melaporkan elemen yang diabaikan beserta jumlahnya, membatasi 5 MB / 20.000 titik tanpa memuat berkas luar, serta mendukung Jenis huruf, Ganti/Tambahkan, dan satu undo.
  - **Buka TTF/OTF/TTC/OTC:** **Proyek › Buka font...** (`Ctrl+K`, atau tarik-lepas saat belum ada proyek terbuka) membaca font lewat `skrifa`/`read-fonts`, mendukung pemilih koleksi dan instans bawaan font variable, menampilkan ringkasan, izin semat `fsType`, dan daftar yang tidak ikut, mengonversi kuadrat dan komposit TrueType menjadi komponen UFO di utas latar dengan Batal, serta menulis lewat folder sementara tanpa mengubah berkas font asli.
- **Impor Foto & Lembar Tulisan Tangan (`0.6.2`):**
  - **Foto satu huruf:** **Glyph › Impor foto huruf...** membersihkan foto PNG/JPG tanpa internet, menghapus garis buku tulis (pelurusan otomatis hingga ±15° dari garis kertas, atau penggeser Putar ±15° pada kertas polos), menjiplak kontur tertutup, menyesuaikan metrik, dan mendukung Ganti/Tambahkan dalam satu undo.
  - **Lembar tulisan tangan:** **Proyek › Buat lembar tulisan tangan...** membuat PDF vektor `A4`/`Letter` lengkap dengan 4 penanda sudut, garis bantu, dan strip 12 titik; **Proyek › Impor lembar tulisan tangan...** meluruskan perspektif, membaca kode halaman, dan memasukkan kotak siap dalam satu undo.
  - **Tebak huruf foto bebas:** **Glyph › Impor huruf dari foto bebas...** memisahkan huruf secara luring, dapat meminta model AI bergambar menebak tiap nomor kotak (dengan pemberitahuan penyedia sebelum kirim), dan memungkinkan Anda mengubah/menerima/menolak sebelum masuk dalam satu undo.
- **Ekspor (`Ctrl+Shift+E`) dan Uji Langsung:**
  - **Ekspor TTF & WOFF2:** buka **Proyek › Ekspor font** (`Ctrl+Shift+E`), pilih TTF dan/atau WOFF2 (OTF menyusul), pilih folder tujuan, lalu ekspor di latar dengan kemajuan di bilah status, tombol Batal, konfirmasi timpa, dan tulis aman lewat berkas sementara (`fontc 2.0.1` dan `ttf2woff2 0.14.1`).
  - **Cek sebelum ekspor:** menghentikan ekspor bila `.notdef`/`space` belum ada (tombol Perbaiki membuat keduanya dalam satu undo), nama keluarga/gaya kosong, metrik memotong huruf, atau ada galat C1–C9, lengkap dengan tombol Tunjukkan/Perbaiki; memberi peringatan untuk glyph kosong, tanpa Unicode, atau kerning yatim.
  - **Uji di Windows & Browser:** **Proyek › Uji di Windows** memasang font sementara per akun di `%LOCALAPPDATA%\Microsoft\Windows\Fonts` dan `HKCU` (berakhiran `" Uji"`/`" Test"`) dan mencopotnya otomatis saat aplikasi ditutup atau dibuka ulang; **Proyek › Uji di browser** membuka halaman pratinjau lokal offline berisi pangram ID/EN, `A–Z`, `a–z`, `0–9`, ukuran bertingkat, dan kotak ketik.
- Tombol ruang kerja di bilah atas, status simpan, cari, pengaturan, bantuan, aksi kontur kontekstual (Titik halus, Titik sudut, Luruskan, Tutup kontur), filter kategori dock Glyph (`A`, `a`, `12`, `?!`, kotak `⋯` dalam satu baris dengan tooltip jumlah terisi), tombol aksi di dock (Kontur, Huruf acuan, Komponen, Spasi, Ubah bentuk, Titik, Glyph terpilih, Tempel), serta tombol tutup dialog dan tab memakai ikon gambar yang konsisten (minimal 28x28) dengan tooltip, pintasan, nama aksesibilitas, dan alasan nonaktif. Alat Perbesar (Z) dan Perkecil (Shift+Z) mendukung klik, seret kotak, balik sementara dengan Alt, dan langkah zoom tetap (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`, `Ctrl+Alt+0`, `Ctrl+1/2/3`).
- Menu Jendela menampilkan atau menyembunyikan tiap panel dan mengatur ulang tata letak. Tab menyembunyikan panel samping di layar kecil. Daftar tab, tampilan panel, tab grup, grup yang diciutkan dan lebar panel disimpan per pengguna di pengaturan aplikasi, tidak di UFO.
  - **Lima fitur AI, masing-masing punya saklar sendiri (`0.6.6`):** **Pengaturan › AI** menjelaskan untuk apa mesin AI dalam aplikasi dan arti tiap mode, lalu mendaftar Rencana AI (`Ctrl+K`), Tanya Tutor (**Bantuan › Tanya**), Pendapat Spasi (tab **Spasi**), Jelaskan temuan (tab **Periksa**), dan Tebak huruf dari foto (**Glyph › Impor huruf dari foto bebas...**), lengkap dengan fungsinya, cara membukanya, dan data yang dikirim. Tiap fitur bisa dimatikan sendiri-sendiri; fitur yang mati tidak pernah mengirim permintaan dari layar mana pun, dan semua yang tidak butuh AI tetap jalan. Pendapat Spasi dan Tebak huruf dari foto butuh mesin yang bisa membaca gambar, jadi ditolak di mode CLI langganan. Hanya satu permintaan AI berjalan dalam satu waktu.
  - **Teks contoh (`0.6.6`):** pratinjau Spasi dimulai dengan `The quick brown fox jumps over the lazy dog.`, dan strip Pratinjau mengecilkan teks (tidak di bawah 16 px) supaya satu kalimat penuh tetap terlihat.
  - **Petunjuk huruf di Pratinjau (`0.7.0`):** huruf yang sudah digambar tampil sebagai garis tepi tipis, huruf yang belum digambar sebagai teks abu-abu. Arahkan kursor ke huruf untuk melihat apakah sudah digambar, belum digambar, atau belum ada di font; klik untuk membukanya (huruf yang belum ada ditambahkan dulu, sebagai satu langkah undo). Ikon **Ukur** (jangka) dan **Penggaris** (penggaris) di toolbar tidak lagi tertukar.
  - **Satu dialog berkas untuk Buka font dan Impor SVG (`0.6.7`):** kedua perintah hanya menampilkan pemilih berkas (tanpa pemilih folder proyek lebih dulu), dan membatalkannya tidak mengubah apa pun. Pemilih font menawarkan TTF, OTF, TTC, dan OTC. Membatalkan konfirmasi Buka atau Simpan sebagai tidak lagi mengubah tujuan Simpan. Impor font yang selesai bertanya dulu sebelum mengganti proyek yang punya perubahan belum disimpan; kalau dibatalkan, proyekmu tetap terbuka dan pesan menyebut folder tempat UFO hasil impor disimpan.
  - **Tanpa kata "UFO" di aplikasi (`0.6.8`):** menu, judul dialog, bantuan, dan pesan memakai kata "proyek" di bahasa Inggris dan Indonesia. Buka font dan Impor SVG punya judul dialog sendiri ("Pilih berkas font", "Pilih berkas SVG"), dan filter Simpan sebagai bernama "Proyek Aksera". Folder proyek tetap berakhiran `.ufo` dan proyek lama dibuka serta disimpan seperti biasa.
  - **Tanpa "UFO" di pesan galat juga (`0.6.9`):** gagal membuka, menyimpan, memulihkan, mengimpor, atau mengekspor tidak lagi menampilkan kalimat bawaan pustaka font; kata itu diganti "proyek" (di bahasa Inggris "project"). Folder proyek yang hilang menampilkan "Folder proyek tidak ditemukan. Mungkin sudah dipindah atau dihapus." beserta lokasinya, dan gagal membuka tidak mengubah dokumen yang sedang terbuka, lokasinya, maupun status belum tersimpannya. Nama folder dan akhiran `.ufo` tidak pernah diubah.
  - **Teks Jelaskan sesuai temuan (`0.6.10`):** di panel Periksa, **Jelaskan** untuk C3, C5, C6, C7, dan C8 dulu menerangkan masalah lain, dan C4 tidak menyebut kontur yang memotong dirinya sendiri. Kini tiap teks menjelaskan hal yang diperiksa aturannya sendiri, dalam bahasa Inggris dan Indonesia. Panel dan alat `run_checks` memakai satu nama per aturan, dan **Tanya AI** tentang satu temuan mengirim kode, nama, dan penjelasannya. Aturan periksa, Perbaiki, dan skema alat tidak berubah.
  - **Pencarian perintah bisa digulir (`0.6.11`):** daftar `Ctrl+K` muat di jendela ukuran apa pun dan bisa digulir sampai perintah terakhir, sedangkan judul dan kolom cari tetap di tempat.
  - **CLI AI terdeteksi dan MCP terpasang sekali klik (`0.6.11`):** Claude Code dan Codex diperiksa di latar belakang dan yang siap pertama langsung dipilih; bila belum ada yang siap, **Pengaturan › AI** memberi tahu langkah berikutnya. **Pasang ke Claude Desktop**, **Pasang ke Claude Code**, dan **Pasang ke Codex** mendaftarkan Aksera di aplikasi itu tanpa menyentuh pengaturan lainnya.
  - **Cek konsistensi gaya dan kerning sekali klik, sebagai draf aman (`0.7.0`):** di dock **Spasi**, **Cek konsistensi** membandingkan glyph dalam keluarga bentuk yang sama (misalnya kapital rata, huruf kecil bulat, ascender) dengan huruf acuan yang Anda ketik atau median keluarga, dan **Kerning pasangan** mengusulkan kerning untuk pasangan terpilih, pasangan di teks pratinjau, atau semua pasangan. Semua angka dihitung lokal oleh mesin yang sama dengan **Kerning ke jarak**; AI hanya menjelaskan dan mengurutkan, dan angka dari AI diabaikan. Draf membuka jendela dengan pratinjau outline sebelum/sesudah per baris, apa yang akan berubah, dan alasan baris dilewati. Centang baris yang diinginkan lalu tekan **Terapkan**. Tidak ada yang berubah sebelum itu, termasuk saat Auto di Pro, dan draf yang dibuat sebelum ada edit lain ditolak karena kedaluwarsa. Terapkan berlaku semua-atau-tidak-sama-sekali dan satu langkah undo. Bertanya ke AI itu opsional, bisa dibatalkan, hanya mengirim temuan atau pasangan dengan nilai lama dan baru (tanpa outline, tanpa path file), dan tiap fitur punya sakelar sendiri di **Pengaturan › AI**. Baris tanpa perbaikan otomatis yang aman, misalnya glyph yang hanya terlalu tinggi, ditampilkan tetapi tidak diubah. Setelah Terapkan, baris status menghitung temuan yang diperbaiki dan glyph yang berubah (dua temuan pada satu glyph tertulis "2 temuan diperbaiki dengan mengubah 1 glyph").
  - **Halaman landing tanpa "UFO" dan dengan tangkapan layar asli (hanya web, tanpa versi aplikasi baru):** halaman publik tidak lagi memakai kata "UFO" di teks, deskripsi gambar, maupun metadata, dan empat gambar alurnya (gambar, periksa, impor, ekspor) adalah tangkapan asli Aksera `0.6.9` dengan teks contoh `The quick brown fox jumps over the lazy dog.`
- Huruf panduan dibaca saat runtime dari Segoe UI atau Arial di Windows. Berkas font sistem tidak dibundel atau disalin ke proyek.

## Jalankan lokal

Dari folder app:

```powershell
$env:PATH = 'C:\vektora-tools\mingw64\bin;' + $env:PATH
cargo run --release --locked --offline -p font-editor-app
```

Berkas aplikasi: `target/x86_64-pc-windows-gnu/release/aksera.exe`. Perubahan PATH hanya untuk shell tersebut. Komputer baru membutuhkan Rust, GNU linker dan dependensi yang sudah diunduh. Berkas aplikasi siap pakai tersedia di GitHub Releases.

Pengaturan, latihan dan pemulihan ada di `%APPDATA%/Aksera` (`%LOCALAPPDATA%/Aksera` bila `APPDATA` kosong), terpisah dari UFO. Bila keduanya kosong, editor menampilkan galat dan tidak menulis berkas tersebut. Uji terisolasi dapat memakai `--zztest-data` dengan nama folder berawalan ZZTest; jalur relatif diletakkan di bawah folder dasar yang sama, bukan folder kerja. Opsi diagnosis hanya ada pada debug atau fitur qa.

## Pengujian dan batasan

Jalankan `cargo test --workspace --locked --offline`, build debug dan release. Uji pustaka compiler: `cargo test -p font-editor-io --features fontc-probe --test fontc_probe --locked --offline`. Masukan tepat tiga glyph dikompilasi ke TTF dan diperiksa, termasuk .notdef yang dibuat compiler.

Tata letak ditargetkan untuk ukuran minimum 1366x768. Screenshot dan laporan uji disimpan di luar repo ini.

Kontur quadratic di berkas UFO ditolak; kurva quadratic dari TTF/OTF yang dibuka dikonversi ke kubik. Identifier titik dan metadata titik pada kontur yang diedit belum dijamin utuh. Ganti nama massal menolak proyek berisi kode fitur agar kode itu tidak rusak. Pemulihan menjaga data proyek dan draf Info font, tetapi tidak memulihkan riwayat undo. Ekspor OTF, versi macOS, dan tanda tangan kode belum tersedia.

## Dependensi

Dialog Windows: rfd 0.18.0, MIT. Compiler font: fontc 2.0.1, MIT/Apache-2.0. WOFF2: ttf2woff2 0.14.1. Pembaca SVG: usvg 0.45.1, Apache-2.0/MIT. Ikon: egui-phosphor 0.15.0, MIT/Apache-2.0. Pembaca font: skrifa 0.49.0 dan read-fonts, MIT/Apache-2.0. Versi tepat ada di Cargo.lock. Crate core dan IO tidak bergantung pada GUI. Font uji di `tests/fixtures/ofl` adalah Source Sans 3 berlisensi SIL Open Font License (lihat `OFL.txt`).

## Lisensi

Aksera dirilis dengan Lisensi MIT. Lihat `LICENSE`.

Perpindahan Mudah/Pro mempertahankan posisi grup panel; ruang tab lanjutan tetap dicadangkan saat tab disembunyikan di Mudah.

## Versi 0.2.3

Nama aplikasi menjadi Aksera dengan monogram Ak sementara. Menu utama tetap teks; ruang kerja, status simpan, Cari, Pengaturan dan Bantuan memakai ikon. Empat aksi titik/kontur menggunakan ikon geometri berbeda, nama aksesibilitas dan alasan ketika nonaktif.

Pengaturan (Ctrl+,) memuat Umum, Tampilan, Menyimpan, Kanvas dan Pintasan; perubahan langsung disimpan dan tiap bagian bisa dikembalikan. Bahasa, tema, ukuran antarmuka, pembukaan awal, snap kisi, font panduan Windows dan ukuran titik bisa diatur. Pintasan dapat diubah di Pro dengan peringatan bentrok; di Mudah hanya dibaca. Simpan otomatis menyimpan proyek terbuka dan membatasi jumlah cadangan aplikasi; pemulihan crash tetap terpisah.

Data aplikasi lama dipindahkan ke folder Aksera. Bila penggantian nama gagal, salinan bertahap dibuat dan sumber dipertahankan. Pengaturan rusak dicadangkan sebelum memakai nilai awal. UFO tidak dimigrasikan. Pengujian memakai folder berpenanda melalui `--zztest-data`.

Z memperbesar, Shift+Z memperkecil; Alt membalik arah, seret kotak memperbesar area. Ctrl+=/Ctrl+- mengubah zoom kanvas, Ctrl+0 menyesuaikan, Ctrl+Alt+0 ukuran sebenarnya. Ctrl+1 membuka Gambar dan Ctrl+3 Info font; Ctrl+2 disediakan untuk ruang kerja Spasi mendatang. Alat Ukur, cermin langsung, overlay overshoot, AI dan ekspor belum termasuk versi ini.

Penutup dialog, panel dan tab memakai garis silang yang sama, nama aksesibilitas sesuai bahasa dan target minimal 28 poin. Tutup kontur tetap memakai ikon kontur; Batal dan penghapusan komponen mempertahankan maknanya.

## Fitur 0.8.0

**Kalimat gaya dan paket rilis, sebagai draf aman (`0.8.0`):** di dock **Gaya**, **Jelaskan gaya dengan kalimat** mengubah kalimat seperti "sedikit lebih tebal" menjadi satu efek yang didukung dan satu angka. AI hanya memilih efek dan angka; bentuknya dihitung lokal dari glyph asli, jadi pratinjau sebelum/sesudah akurat dan slider intensitas tidak pernah menumpuk. Permintaan yang tidak didukung ditolak dengan kata-kata. Tidak ada yang berubah sebelum **Terapkan**; Terapkan menolak draf kedaluwarsa, efek Pro tanpa Pro, dan batch yang gagal pada satu glyph, dan berlaku satu langkah undo. **Ekspor › Paket rilis** membuat paket teks (usulan nama, deskripsi pendek dan panjang, spesimen, lisensi, catatan) dari metadata asli: lisensi yang tidak ada tertulis "belum ditentukan", klaim AI seperti "bebas merek dagang" atau "semua bahasa" dibuang, dan spesimen hanya memakai karakter yang ada di font. Simpan tidak pernah menimpa tanpa centang Anda, dan **Terapkan nama** perlu konfirmasi kedua. Tiap fitur punya sakelar sendiri di **Pengaturan › AI**.


Uji penerimaan AI Tahap 2 memerlukan variabel AKSERA_REAL_AI_OUT dan gagal bila penyedia gagal, respons tidak valid, atau spesimen memakai karakter yang tidak tersedia. Status validasi lengkap ada di PR #14.
